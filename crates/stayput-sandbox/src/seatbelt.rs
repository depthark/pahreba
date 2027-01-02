//! macOS: a Seatbelt profile that denies everything and then opens the folders of this run.
//! No path is ever written into the profile text; paths travel as parameters (`-D`), so a folder
//! name cannot become a rule.

use std::{
    ffi::OsString,
    fmt::Write,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use stayput_guard::Refusal;

use crate::{
    proxy::{Dialer, Proxy},
    scan::Found,
    supervisor::Job,
    unix::{GUEST_CONNECTIONS, Start, View, proxy_env},
};

const TOOL: &str = "/usr/bin/sandbox-exec";

/// Folders of the system and of its developer tools. Homebrew without `etc` and `var`, which
/// hold the settings and databases of services.
const SYSTEM: &[&str] = &[
    "/usr",
    "/bin",
    "/sbin",
    "/System",
    "/Library/Apple",
    "/Library/Developer/CommandLineTools",
    "/Applications/Xcode.app/Contents",
    "/private/var/db/dyld",
    "/private/var/select",
    "/private/var/db/xcode_select_link",
    "/private/etc",
    "/opt/homebrew/bin",
    "/opt/homebrew/sbin",
    "/opt/homebrew/lib",
    "/opt/homebrew/opt",
    "/opt/homebrew/Cellar",
    "/opt/homebrew/share",
    "/opt/homebrew/include",
    "/opt/homebrew/libexec",
    "/opt/homebrew/etc/openssl@3",
    "/opt/homebrew/etc/ca-certificates",
];

/// Facts about the machine that programs ask for. Never all of `sysctl`: with it, `kern.procargs2`
/// hands out the environment of every process of the user, keys included. That also needs the
/// explicit deny of `process-info` below: "deny default" leaves it open.
const FACTS: &[&str] = &[
    "kern.argmax",
    "kern.boottime",
    "kern.clockrate",
    "kern.hostname",
    "kern.iossupportversion",
    "kern.maxfiles",
    "kern.maxfilesperproc",
    "kern.maxproc",
    "kern.maxprocperuid",
    "kern.ngroups",
    "kern.osproductversion",
    "kern.osrelease",
    "kern.ostype",
    "kern.osvariant_status",
    "kern.osversion",
    "kern.secure_kernel",
    "kern.usrstack64",
    "kern.version",
    "sysctl.proc_translated",
];
const FACT_GROUPS: &[&str] = &["hw.", "machdep.cpu.", "vm."];

/// Certificate lists are public, although their names end like keys.
const TRUST_STORES: &[&str] =
    &["/private/etc/ssl", "/opt/homebrew/etc/openssl@3/cert.pem", "/opt/homebrew/etc/ca-certificates/cert.pem"];

/// A regular expression for one of several names in any case, as the disk ignores it.
fn any_of(names: &[&str]) -> String {
    let one = |name: &&str| {
        name.chars().fold(String::new(), |mut all, c| {
            if c.is_ascii_alphabetic() {
                let _ = write!(all, "[{}{}]", c.to_ascii_lowercase(), c.to_ascii_uppercase());
            } else if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                all.push(c);
            } else {
                all.push('\\');
                all.push(c);
            }
            all
        })
    };
    format!("({})", names.iter().map(one).collect::<Vec<_>>().join("|"))
}

/// `.git` as a whole and Stayput's own data are read-only (decision 0005).
fn control_rules() -> String {
    format!("(deny file-write* (regex #\"/{}(/|$)\"))\n", any_of(&[".git", ".stayput"]))
}

/// One rule for each name. All names in one expression would be longer than the 1024 characters
/// that `sandbox-exec` can read.
fn each(names: &[&str], before: &str, after: &str) -> String {
    names.iter().map(|name| format!("\n    (regex #\"{before}{}{after}\")", any_of(&[name]))).collect()
}

/// The names the Guard calls secret. Files that exist are also hidden one by one, because
/// `classify` knows more spellings than these expressions; this covers what appears later.
fn secret_rules() -> String {
    use stayput_guard::paths::{
        BACKUP_ENDINGS, SECRET_DIRS, SECRET_ENDINGS, SECRET_EXAMPLES, SECRET_FILES, SECRET_KEY_PREFIXES, SECRET_PAIRS,
        SECRET_PREFIXES,
    };
    let pairs: String =
        SECRET_PAIRS.iter().map(|(parent, name)| each(&[name], &format!("/{}/", any_of(&[parent])), "(/|$)")).collect();
    let copies = format!("{}*$", any_of(BACKUP_ENDINGS));
    format!(
        "(deny file-read* file-write*{dirs}{pairs}\n  \
         (require-all\n   (require-any{files}{prefixes}{endings})\n   (require-not (require-any{examples})))\n  \
         (require-all\n   (require-any{keys})\n   (require-not (regex #\"[.]pub$\"))))\n",
        dirs = each(SECRET_DIRS, "/", "(/|$)"),
        files = each(SECRET_FILES, "/", &copies),
        prefixes = each(SECRET_PREFIXES, "/", "[^/]*$"),
        endings = each(SECRET_ENDINGS, "", &copies),
        examples = each(SECRET_EXAMPLES, "/", "$"),
        keys = each(SECRET_KEY_PREFIXES, "/", "[^/]*$"),
    )
}

/// Parameters of the profile: a name in the text, the path on the command line.
#[derive(Default)]
struct Params(Vec<(String, PathBuf)>);

impl Params {
    fn add(&mut self, path: &Path) -> String {
        let name = format!("P{}", self.0.len());
        let used = format!("(param \"{name}\")");
        self.0.push((name, path.to_owned()));
        used
    }
}

fn profile(view: &View, hidden: &[PathBuf], port: Option<u16>, params: &mut Params) -> String {
    let fixed =
        |kind: &str, paths: &[&str]| paths.iter().map(|path| format!(" ({kind} \"{path}\")")).collect::<String>();
    let workspace = params.add(&view.workspace);
    let scratch = params.add(&view.scratch);
    let toolchains: Vec<String> = view.read_only.iter().map(|path| params.add(path)).collect();
    let settings: Vec<String> = view.settings.iter().map(|path| params.add(path)).collect();
    let roots = [&workspace, &scratch].into_iter().chain(&toolchains);
    let inside: String = roots.clone().map(|root| format!(" (subpath {root})")).collect();
    // Enough to walk down to each folder, not to look around next to it.
    let ancestors: String = roots.chain(&settings).map(|root| format!(" (path-ancestors {root})")).collect();
    let system = fixed("subpath", SYSTEM);
    let facts = fixed("sysctl-name", FACTS) + &fixed("sysctl-name-prefix", FACT_GROUPS);
    let above_system = fixed("path-ancestors", SYSTEM);

    let mut text = format!(
        "(version 1)\n(deny default)\n\
         (allow process-fork)\n(allow process-exec)\n(allow sysctl-read{facts})\n\
         (allow signal (target same-sandbox))\n\
         (deny process-info*)\n(allow process-info* (target same-sandbox))\n\
         (allow mach-lookup (global-name (param \"RUN\")))\n\
         (allow file-read-data (literal \"/\"))\n\
         (allow file-read-metadata (literal \"/tmp\") (literal \"/var\") (literal \"/etc\"){system}{above_system}{ancestors})\n\
         (allow file-read* file-map-executable{system}{inside}\n  \
         (literal \"/Library/Preferences/com.apple.dt.Xcode.plist\"))\n\
         (deny file-read* (subpath \"/usr/local/etc\") (subpath \"/usr/local/var\"))\n\
         (allow file-read* (literal \"/dev/null\") (literal \"/dev/zero\") (literal \"/dev/random\")\n  \
         (literal \"/dev/urandom\") (literal \"/dev/dtracehelper\") (subpath \"/dev/fd\"))\n\
         (allow file-ioctl (literal \"/dev/null\") (literal \"/dev/dtracehelper\"))\n\
         (allow file-write* (literal \"/dev/null\") (subpath \"/dev/fd\") (subpath {workspace}))\n"
    );
    // Flags and access lists can stop Stayput from taking a change back.
    text.push_str("(deny file-write-flags)\n(deny file-write-acl)\n");
    text.push_str(&control_rules());
    // After the control rules: the scratch folder may lie inside Stayput's own data folder.
    let _ = writeln!(text, "(allow file-write* (subpath {scratch}))");
    text.push_str(&secret_rules());
    let _ = writeln!(text, "(allow file-read*{})", fixed("subpath", TRUST_STORES));
    if matches!(view.start, Start::Program { .. }) {
        text.push_str(&guest_rules(&settings, &toolchains));
    }
    for path in hidden {
        let path = params.add(path);
        let _ = writeln!(text, "(deny file-read* file-write* (subpath {path}))");
    }
    if let Some(port) = port {
        let _ = writeln!(text, "(allow network-outbound (remote ip \"localhost:{port}\"))");
    }
    text
}

/// After the secret rules, as the last match wins: the guest's own login files must stay open.
/// The program and its runtime stay read only, also when they lie inside a settings folder.
fn guest_rules(settings: &[String], toolchains: &[String]) -> String {
    let mut text = String::new();
    for folder in settings {
        let _ = writeln!(text, "(allow file-read* file-map-executable file-write* (subpath {folder}))");
    }
    for path in toolchains {
        let _ = writeln!(text, "(deny file-write* (subpath {path}))");
    }
    text.push_str("(deny file-write-flags)\n(deny file-write-acl)\n");
    text
}

fn marker() -> String {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_nanos());
    format!("stayput.run.{}.{now}.{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed))
}

pub(crate) struct Prepared {
    pub(crate) job: Job,
    _proxy: Option<Proxy>,
}

pub(crate) fn prepare(
    view: &View,
    tool: Option<&Path>,
    hosts: Option<&[String]>,
    dialer: Arc<dyn Dialer>,
) -> Result<Prepared, Refusal> {
    let tool = tool.unwrap_or(Path::new(TOOL));
    if !tool.is_file() {
        return Err(Refusal::MissingHelper(tool.display().to_string()));
    }
    // Names are matched by the profile; only hard links have to be looked up.
    let mut found = Found::default();
    found.scan(&view.workspace, true)?;
    found.scan(&view.scratch, true)?;
    let mut hidden = found.hidden_files;
    hidden.extend(found.hidden_dirs);

    let (proxy, port) = match hosts {
        Some(hosts) => {
            let (proxy, port) = Proxy::tcp(hosts, dialer)
                .map_err(|error| Refusal::Setup(format!("the proxy did not start: {error}")))?;
            if matches!(view.start, Start::Program { .. }) {
                proxy.allow(GUEST_CONNECTIONS);
            }
            (Some(proxy), Some(port))
        }
        None => (None, None),
    };
    let marker = marker();
    let mut params = Params::default();
    let text = profile(view, &hidden, port, &mut params);
    let mut args: Vec<OsString> = vec!["-p".into(), text.into(), "-D".into(), format!("RUN={marker}").into()];
    for (name, path) in params.0 {
        let mut define = OsString::from(format!("{name}="));
        define.push(path);
        args.extend(["-D".into(), define]);
    }
    args.extend(view.start.argv());
    let job = Job {
        program: tool.to_owned(),
        args,
        input: Vec::new(),
        interactive: matches!(view.start, Start::Program { .. }),
        env: port.map_or_else(|| view.env.clone(), |port| proxy_env(&view.env, port)),
        cwd: view.cwd.clone(),
        wall_ms: view.wall_ms(),
        marker,
        placeholders: Vec::new(),
    };
    Ok(Prepared { job, _proxy: proxy })
}

/// The sweep relies on a private function, so it is tried before the first command: a sleeping
/// sandboxed process has to be found.
pub(crate) fn prove(view: &View, tool: Option<&Path>) -> Result<(), Refusal> {
    let mut sleeper = prepare(view, tool, None, Arc::new(crate::proxy::Internet))?.job;
    let program = std::mem::take(&mut sleeper.program);
    // The script is the last argument.
    sleeper.args.pop();
    sleeper.args.push("exec /bin/sleep 20".into());
    let mut child = std::process::Command::new(program)
        .args(&sleeper.args)
        .env_clear()
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|error| Refusal::Setup(error.to_string()))?;
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut found = false;
    while !found && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
        found = crate::sweep::marked(&sleeper.marker).iter().any(|&pid| u32::try_from(pid) == Ok(child.id()));
    }
    let _ = child.kill();
    let _ = child.wait();
    if found {
        Ok(())
    } else {
        Err(Refusal::NotAllowed("the processes of a command cannot be found on this system".to_owned()))
    }
}
