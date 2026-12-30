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

use vatra_guard::Refusal;

use crate::{
    proxy::{Dialer, Proxy},
    scan::Found,
    supervisor::Job,
    unix::{View, proxy_env, shell},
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

/// The same names as `vatra_guard::paths`; a test compares them.
pub(crate) mod names {
    pub(crate) const SECRET_DIRS: &[&str] = &[".ssh", ".aws", ".gnupg", ".kube", ".docker", ".azure", "keychains"];
    pub(crate) const SECRET_FILES: &[&str] =
        &[".env", ".netrc", ".npmrc", ".pypirc", ".git-credentials", "auth.json", "credentials", "credentials.json"];
    pub(crate) const SECRET_PREFIXES: &[&str] = &[".env.", "id_rsa", "id_ed25519", "id_ecdsa"];
    pub(crate) const SECRET_ENDINGS: &[&str] = &[".pem", ".key", ".p12", ".pfx", ".keystore", ".kdbx"];
    pub(crate) const SECRET_EXAMPLES: &[&str] = &[".env.example", ".env.sample", ".env.template"];
    pub(crate) const GIT_CONTROL: &[&str] = &["config", "config.worktree", "hooks", "info", "modules", "worktrees"];
}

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

/// Writing git control files and Vatra's own data.
fn control_rules() -> String {
    let git = any_of(&[".git"]);
    // `commondir` points git to another folder for its settings and hooks.
    let mut inner = names::GIT_CONTROL.to_vec();
    inner.push("commondir");
    format!(
        "(deny file-write*\n  (regex #\"/{git}$\")\n  (regex #\"/{git}/{inner}(/|$)\")\n  (regex #\"/{own}(/|$)\"))\n",
        inner = any_of(&inner),
        own = any_of(&[".vatra"]),
    )
}

fn secret_rules() -> String {
    use names::{SECRET_DIRS, SECRET_ENDINGS, SECRET_EXAMPLES, SECRET_FILES, SECRET_PREFIXES};
    format!(
        "(deny file-read* file-write*\n  (regex #\"/{dirs}(/|$)\")\n  \
         (require-all\n    (require-any (regex #\"/{files}$\") (regex #\"/{prefixes}[^/]*$\") (regex #\"{endings}$\"))\n    \
         (require-not (regex #\"/{examples}$\"))))\n",
        dirs = any_of(SECRET_DIRS),
        files = any_of(SECRET_FILES),
        prefixes = any_of(SECRET_PREFIXES),
        endings = any_of(SECRET_ENDINGS),
        examples = any_of(SECRET_EXAMPLES),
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
    let roots = [&workspace, &scratch].into_iter().chain(&toolchains);
    let inside: String = roots.clone().map(|root| format!(" (subpath {root})")).collect();
    // Enough to walk down to each folder, not to look around next to it.
    let ancestors: String = roots.map(|root| format!(" (path-ancestors {root})")).collect();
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
    text.push_str(&control_rules());
    // After the control rules: the scratch folder may lie inside Vatra's own data folder.
    let _ = writeln!(text, "(allow file-write* (subpath {scratch}))");
    text.push_str(&secret_rules());
    let _ = writeln!(text, "(allow file-read*{})", fixed("subpath", TRUST_STORES));
    for path in hidden {
        let path = params.add(path);
        let _ = writeln!(text, "(deny file-read* file-write* (subpath {path}))");
    }
    if let Some(port) = port {
        let _ = writeln!(text, "(allow network-outbound (remote ip \"localhost:{port}\"))");
    }
    text
}

fn marker() -> String {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_nanos());
    format!("vatra.run.{}.{now}.{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed))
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
    args.extend(shell(&view.command));
    let job = Job {
        program: tool.to_owned(),
        args,
        input: Vec::new(),
        env: port.map_or_else(|| view.env.clone(), |port| proxy_env(&view.env, port)),
        cwd: view.cwd.clone(),
        wall_ms: u64::try_from(view.wall.as_millis()).unwrap_or(u64::MAX),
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The Guard's lists are private, so they are copied here and compared with its source.
    #[test]
    fn names_match_the_guard() {
        let source = include_str!("../../vatra-guard/src/paths.rs");
        for (name, ours) in [
            ("SECRET_DIRS", names::SECRET_DIRS),
            ("SECRET_FILES", names::SECRET_FILES),
            ("SECRET_PREFIXES", names::SECRET_PREFIXES),
            ("SECRET_ENDINGS", names::SECRET_ENDINGS),
            ("SECRET_EXAMPLES", names::SECRET_EXAMPLES),
            ("GIT_CONTROL", names::GIT_CONTROL),
        ] {
            let start = source.find(&format!("const {name}:")).unwrap();
            let list = source[start..].split_once('=').unwrap().1.split_once(';').unwrap().0;
            let theirs: Vec<&str> = list.split('"').skip(1).step_by(2).collect();
            assert_eq!(theirs, ours, "{name}");
        }
    }
}
