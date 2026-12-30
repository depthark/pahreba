//! Linux: the system `bwrap` builds a new root with only the folders of this run, in its own user,
//! process, network, IPC and host name namespaces. Inside, the `inner` helper adds Landlock and
//! seccomp. Secrets are covered by empty mounts, git control files by read-only mounts.

pub(crate) mod inner;

use std::{
    ffi::OsString,
    fs,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::Arc,
};

use vatra_guard::Refusal;

use crate::{
    HELPER_FLAG,
    proxy::{Dialer, Proxy},
    scan::Found,
    supervisor::{Job, THIS_FOLDER},
    unix::{View, proxy_env, shell},
};

const TOOLS: &[&str] = &["/usr/bin/bwrap", "/bin/bwrap", "/usr/local/bin/bwrap"];
/// Places of the program itself and of the proxy inside the sandbox.
const HELPER: &str = "/.vatra-helper";
const PROXY: &str = "/.vatra-proxy.sock";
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

/// Parts of a repository that decide what git runs. `commondir` can point it elsewhere.
const GIT_DIRS: &[&str] = &["hooks", "info", "modules", "worktrees"];
const GIT_FILES: &[&str] = &["config", "config.worktree", "commondir"];

pub(crate) struct Prepared {
    pub(crate) job: Job,
    _proxy: Option<Proxy>,
    _files: tempfile::TempDir,
}

/// Files of this run that are mounted where a repository has none.
struct Sources {
    empty: PathBuf,
    this_folder: PathBuf,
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

    /// A mount point cannot be renamed or removed, and what is below it stays as mounted.
    fn repository(&mut self, git: &Path, sources: &Sources) {
        let Ok(meta) = git.symlink_metadata() else { return };
        if meta.is_file() {
            // The pointer of a worktree or a submodule.
            self.read_only(git);
        }
        if !meta.is_dir() {
            return;
        }
        self.add(&[&"--bind", &git, &git]);
        for name in GIT_DIRS {
            let path = git.join(name);
            if path.symlink_metadata().is_ok() {
                self.read_only(&path);
            } else {
                self.empty_dir(&path);
                self.placeholders.push(path);
            }
        }
        for name in GIT_FILES {
            let path = git.join(name);
            if path.symlink_metadata().is_ok() {
                self.read_only(&path);
            } else {
                // An empty `commondir` breaks git; "this folder" means the same as no file.
                let source = if *name == "commondir" { &sources.this_folder } else { &sources.empty };
                self.add(&[&"--ro-bind", source, &path]);
                self.placeholders.push(path);
            }
        }
    }

    /// Repositories and Vatra's data at the root must not appear during the run either.
    fn control(&mut self, workspace: &Path, found: &Found, sources: &Sources) {
        let mut git = found.git.clone();
        git.sort();
        let mut outer: Vec<&PathBuf> = Vec::new();
        for path in &git {
            if !outer.iter().any(|done| path.starts_with(done)) {
                self.repository(path, sources);
                outer.push(path);
            }
        }
        for path in &found.own {
            self.read_only(path);
        }
        for name in [".git", ".vatra"] {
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

fn mounts(view: &View, sources: &Sources) -> Result<Mounts, Refusal> {
    // Hard links only matter where the command can write or where the user's files are.
    let mut found = Found::default();
    found.scan(&view.workspace, true)?;
    found.scan(&view.scratch, true)?;
    let mut toolchains = Found::default();
    for folder in &view.read_only {
        toolchains.scan(folder, false)?;
    }

    let mut mounts = Mounts::default();
    for word in ["--unshare-user", "--unshare-pid", "--unshare-net", "--unshare-ipc", "--unshare-uts"] {
        mounts.add(&[&word]);
    }
    mounts.add(&[&"--unshare-cgroup-try", &"--die-with-parent", &"--new-session", &"--cap-drop", &"ALL"]);
    system_folders(&mut mounts);
    mounts.add(&[&"--proc", &"/proc", &"--dev", &"/dev", &"--tmpfs", &"/tmp"]);
    for folder in &view.read_only {
        mounts.read_only(folder);
    }
    for folder in [&view.scratch, &view.workspace] {
        mounts.add(&[&"--bind", folder, folder]);
    }
    mounts.control(&view.workspace, &found, sources);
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
    let files = tempfile::Builder::new().prefix("vatra-run-").tempdir().map_err(setup)?;
    let sources = Sources { empty: files.path().join("empty"), this_folder: files.path().join("this-folder") };
    fs::write(&sources.empty, "").map_err(setup)?;
    fs::write(&sources.this_folder, THIS_FOLDER).map_err(setup)?;
    let mut mounts = mounts(view, &sources)?;
    let own = std::env::current_exe().map_err(setup)?;
    mounts.add(&[&"--ro-bind", &own, &HELPER]);

    let mut env = view.env.clone();
    let proxy = match hosts {
        Some(hosts) => {
            let socket = files.path().join("proxy");
            let proxy = Proxy::unix(hosts, dialer, &socket)
                .map_err(|error| Refusal::Setup(format!("the proxy did not start: {error}")))?;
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

    let mut args: Vec<OsString> = ["--args", "0", "--", HELPER, HELPER_FLAG, "inner"].map(OsString::from).into();
    if proxy.is_some() {
        args.push("--bridge".into());
    }
    for folder in &view.read_only {
        args.extend(["--ro".into(), folder.into()]);
    }
    for folder in [&view.workspace, &view.scratch] {
        args.extend(["--rw".into(), folder.into()]);
    }
    args.push("--".into());
    args.extend(shell(&view.command));

    let input = mounts.args.iter().flat_map(|arg| arg.as_bytes().iter().copied().chain([0])).collect();
    let job = Job {
        program,
        args,
        input,
        env: Vec::new(),
        cwd: view.cwd.clone(),
        wall_ms: u64::try_from(view.wall.as_millis()).unwrap_or(u64::MAX),
        marker: String::new(),
        placeholders: mounts.placeholders,
    };
    Ok(Prepared { job, _proxy: proxy, _files: files })
}

/// The test command has already shown everything that can be shown here.
pub(crate) fn prove(_view: &View, _tool: Option<&Path>) -> Result<(), Refusal> {
    Ok(())
}
