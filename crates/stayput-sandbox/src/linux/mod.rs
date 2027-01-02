//! Linux: the system `bwrap` builds a new root with only the folders of this run, in its own user,
//! process, network, IPC and host name namespaces. Inside, the `inner` helper adds Landlock and
//! seccomp. Secrets are covered by empty mounts, `.git` by read-only mounts.

pub(crate) mod inner;

use std::{
    ffi::OsString,
    fs,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::Arc,
};

use stayput_guard::Refusal;

use crate::{
    HELPER_FLAG,
    proxy::{Dialer, Proxy},
    scan::Found,
    supervisor::Job,
    unix::{GUEST_CONNECTIONS, Start, View, proxy_env},
};

const TOOLS: &[&str] = &["/usr/bin/bwrap", "/bin/bwrap", "/usr/local/bin/bwrap"];
/// Places of the program itself and of the proxy inside the sandbox.
const HELPER: &str = "/.stayput-helper";
const PROXY: &str = "/.stayput-proxy.sock";
/// The port of the bridge. Every sandbox has its own network, so it is always free.
const PORT: u16 = 3128;
/// `bwrap` stops at 9000 arguments.
const MAX_ARGS: usize = 8800;

/// Only what programs need to start and to check certificates, not all of `/etc`.
const ETC: &[&str] = &[
    "/etc/alternatives",
    "/etc/ld.so.cache",
    "/etc/ld.so.conf",
    "/etc/ld.so.conf.d",
    "/etc/passwd",
    "/etc/group",
    "/etc/nsswitch.conf",
    "/etc/localtime",
    "/etc/ssl/certs",
    "/etc/pki/tls/certs",
    "/etc/pki/ca-trust",
];

pub(crate) struct Prepared {
    pub(crate) job: Job,
    _proxy: Option<Proxy>,
    _files: tempfile::TempDir,
}

#[derive(Default)]
struct Mounts {
    args: Vec<OsString>,
    placeholders: Vec<PathBuf>,
}

impl Mounts {
    fn add(&mut self, words: &[&dyn AsRef<std::ffi::OsStr>]) {
        self.args.extend(words.iter().map(|word| word.as_ref().to_owned()));
    }

    fn read_only(&mut self, path: &Path) {
        self.add(&[&"--ro-bind", &path, &path]);
    }

    fn empty_dir(&mut self, path: &Path) {
        self.add(&[&"--tmpfs", &path, &"--remount-ro", &path]);
    }

    /// Every `.git` and all of Stayput's data are read-only. A mount point cannot be renamed or
    /// removed. At the root of the workspace none may appear during the run either.
    fn control(&mut self, workspace: &Path, found: &Found) {
        for path in found.git.iter().chain(&found.own) {
            // A link has nothing to mount; the core looks at it after the run.
            if path.symlink_metadata().is_ok_and(|meta| !meta.is_symlink()) {
                self.read_only(path);
            }
        }
        for name in [".git", ".stayput"] {
            let path = workspace.join(name);
            if path.symlink_metadata().is_err() {
                self.empty_dir(&path);
                self.placeholders.push(path);
            }
        }
    }

    fn hide(&mut self, found: &Found) {
        for path in &found.hidden_dirs {
            self.empty_dir(path);
        }
        for path in &found.hidden_files {
            // Mounted without devices, so even opening it is refused.
            self.add(&[&"--ro-bind", &"/dev/null", &path]);
        }
    }
}

fn system_folders(mounts: &mut Mounts) {
    mounts.read_only(Path::new("/usr"));
    for name in ["/bin", "/sbin", "/lib", "/lib32", "/lib64"] {
        match fs::read_link(name) {
            Ok(target) => mounts.add(&[&"--symlink", &target, &name]),
            Err(_) if Path::new(name).is_dir() => mounts.read_only(Path::new(name)),
            Err(_) => {}
        }
    }
    for path in ETC {
        mounts.add(&[&"--ro-bind-try", path, path]);
    }
}

fn mounts(view: &View) -> Result<Mounts, Refusal> {
    // Hard links only matter where the command can write or where the user's files are.
    let mut found = Found::default();
    found.scan(&view.workspace, true)?;
    found.scan(&view.scratch, true)?;
    let mut toolchains = Found::default();
    // A guest's program is a single file, which has nothing to look through.
    for folder in view.read_only.iter().filter(|path| path.is_dir()) {
        toolchains.scan(folder, false)?;
    }

    let mut mounts = Mounts::default();
    for word in ["--unshare-user", "--unshare-pid", "--unshare-net", "--unshare-ipc", "--unshare-uts"] {
        mounts.add(&[&word]);
    }
    mounts.add(&[&"--unshare-cgroup-try", &"--die-with-parent", &"--new-session", &"--cap-drop", &"ALL"]);
    system_folders(&mut mounts);
    mounts.add(&[&"--proc", &"/proc", &"--dev", &"/dev", &"--tmpfs", &"/tmp"]);
    // Before the read-only folders, which may lie inside a settings folder and must stay so.
    for folder in &view.settings {
        mounts.add(&[&"--bind", folder, folder]);
    }
    for folder in &view.read_only {
        mounts.read_only(folder);
    }
    for folder in [&view.scratch, &view.workspace] {
        mounts.add(&[&"--bind", folder, folder]);
    }
    mounts.control(&view.workspace, &found);
    mounts.hide(&found);
    mounts.hide(&toolchains);
    Ok(mounts)
}

fn find_tool(tool: Option<&Path>) -> Result<PathBuf, Refusal> {
    let found = match tool {
        Some(tool) => Some(tool).filter(|tool| tool.is_file()),
        None => TOOLS.iter().map(Path::new).find(|tool| tool.is_file()),
    };
    found.map(Path::to_owned).ok_or_else(|| Refusal::MissingHelper("bwrap (package bubblewrap)".to_owned()))
}

pub(crate) fn prepare(
    view: &View,
    tool: Option<&Path>,
    hosts: Option<&[String]>,
    dialer: Arc<dyn Dialer>,
) -> Result<Prepared, Refusal> {
    let program = find_tool(tool)?;
    let setup = |error: std::io::Error| Refusal::Setup(error.to_string());
    let files = tempfile::Builder::new().prefix("stayput-run-").tempdir().map_err(setup)?;
    let mut mounts = mounts(view)?;
    let own = std::env::current_exe().map_err(setup)?;
    mounts.add(&[&"--ro-bind", &own, &HELPER]);

    let mut env = view.env.clone();
    let proxy = match hosts {
        Some(hosts) => {
            let socket = files.path().join("proxy");
            let proxy = Proxy::unix(hosts, dialer, &socket)
                .map_err(|error| Refusal::Setup(format!("the proxy did not start: {error}")))?;
            if matches!(view.start, Start::Program { .. }) {
                proxy.allow(GUEST_CONNECTIONS);
            }
            mounts.add(&[&"--ro-bind", &socket, &PROXY]);
            env = proxy_env(&env, PORT);
            Some(proxy)
        }
        None => None,
    };
    mounts.add(&[&"--clearenv"]);
    for (name, value) in &env {
        mounts.add(&[&"--setenv", name, value]);
    }
    mounts.add(&[&"--chdir", &view.cwd]);
    if mounts.args.len() > MAX_ARGS {
        return Err(Refusal::Setup("there are too many secret files to hide".to_owned()));
    }

    let interactive = matches!(view.start, Start::Program { .. });
    // The supervisor of a guest adds `--args` with a descriptor of its own.
    let mut args: Vec<OsString> = if interactive { Vec::new() } else { ["--args", "0"].map(OsString::from).into() };
    args.extend(["--", HELPER, HELPER_FLAG, "inner"].map(OsString::from));
    if proxy.is_some() {
        args.push("--bridge".into());
    }
    for folder in &view.read_only {
        args.extend(["--ro".into(), folder.into()]);
    }
    for folder in [&view.workspace, &view.scratch].into_iter().chain(&view.settings) {
        args.extend(["--rw".into(), folder.into()]);
    }
    args.push("--".into());
    args.extend(view.start.argv());

    let input = mounts.args.iter().flat_map(|arg| arg.as_bytes().iter().copied().chain([0])).collect();
    let job = Job {
        program,
        args,
        input,
        interactive,
        env: Vec::new(),
        cwd: view.cwd.clone(),
        wall_ms: view.wall_ms(),
        marker: String::new(),
        placeholders: mounts.placeholders,
    };
    Ok(Prepared { job, _proxy: proxy, _files: files })
}

/// The test command has already shown everything that can be shown here.
pub(crate) fn prove(_view: &View, _tool: Option<&Path>) -> Result<(), Refusal> {
    Ok(())
}
