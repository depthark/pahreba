//! The part of the backend that macOS and Linux share: check the policy, start the proxy, let the
//! platform describe the job, prove that isolation works before the first command.

use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use pahreba_contracts::{NetRequest, PathClass};
use pahreba_guard::{
    GuestEnvironment, GuestPolicy, Refusal, RunEnd, RunResult, Running, SECRET_PLACES, Sandbox, SandboxPolicy,
    StopFlag, StreamKind, check_settings, classify,
};

use crate::{
    client,
    proxy::{Dialer, Internet},
    supervisor::{self, STARTED},
};

#[cfg(target_os = "linux")]
use crate::linux as platform;
#[cfg(target_os = "macos")]
use crate::seatbelt as platform;

/// What a command or a guest may see, with every path resolved.
pub(crate) struct View {
    pub(crate) start: Start,
    pub(crate) cwd: PathBuf,
    pub(crate) workspace: PathBuf,
    pub(crate) scratch: PathBuf,
    pub(crate) read_only: Vec<PathBuf>,
    /// Settings folders of a guest, read and write. Empty for a command.
    pub(crate) settings: Vec<PathBuf>,
    pub(crate) env: Vec<(String, String)>,
    /// `None` for a guest, which runs until it is stopped.
    pub(crate) wall: Option<Duration>,
}

impl View {
    pub(crate) fn wall_ms(&self) -> Option<u64> {
        self.wall.map(|wall| u64::try_from(wall.as_millis()).unwrap_or(u64::MAX))
    }
}

pub(crate) enum Start {
    Command(String),
    /// A guest: a program with its own pipes.
    Program {
        program: PathBuf,
        args: Vec<String>,
    },
}

impl Start {
    /// One shell writes the marker and then becomes, or runs, what was asked for.
    pub(crate) fn argv(&self) -> Vec<OsString> {
        match self {
            // The first line closes the input and writes the marker, and a shell runs a line
            // before it reads the next, also one with a syntax error.
            Self::Command(command) => {
                let script = format!("exec </dev/null; printf '\\{STARTED:03o}' >&2\n{command}");
                ["/bin/sh".into(), "-c".into(), "--".into(), script.into()].into()
            }
            // Program and arguments are arguments, never shell text. The input stays open, and
            // the logs of the guest go nowhere: they can hold tokens.
            Self::Program { program, args } => {
                let script = format!("printf '\\{STARTED:03o}' >&2; exec \"$0\" \"$@\" 2>/dev/null");
                let mut all: Vec<OsString> =
                    ["/bin/sh".into(), "-c".into(), "--".into(), script.into(), program.into()].into();
                all.extend(args.iter().map(OsString::from));
                all
            }
        }
    }
}

/// Connections a guest may hold open at once: model streams, their retries and its own tools.
pub(crate) const GUEST_CONNECTIONS: usize = 256;

static PROVEN: AtomicBool = AtomicBool::new(false);

pub(crate) struct Isolated {
    tool: Option<PathBuf>,
    dialer: Arc<dyn Dialer>,
    /// A replaced tool is never remembered as working.
    real: bool,
}

impl Default for Isolated {
    fn default() -> Self {
        Self { tool: None, dialer: Arc::new(Internet), real: true }
    }
}

impl Isolated {
    #[cfg(debug_assertions)]
    pub(crate) fn new(tool: Option<PathBuf>, dialer: Option<Arc<dyn Dialer>>) -> Self {
        let real = tool.is_none();
        Self { tool, dialer: dialer.unwrap_or_else(|| Arc::new(Internet)), real }
    }

    fn execute(
        &self,
        view: &View,
        net: &NetRequest,
        limit: usize,
        stop: &StopFlag,
        on_output: &mut dyn FnMut(StreamKind, &[u8]),
    ) -> Result<RunResult, Refusal> {
        let hosts = match net {
            NetRequest::Closed => None,
            NetRequest::Hosts(hosts) => Some(hosts.as_slice()),
        };
        // `prepared` holds the proxy and temporary files for as long as the command runs.
        let prepared = platform::prepare(view, self.tool.as_deref(), hosts, Arc::clone(&self.dialer))?;
        let result = client::run(&prepared.job, limit, stop, on_output);
        drop(prepared);
        result
    }

    /// Runs a command that tries to read a file outside its folders.
    fn prove(&self) -> Result<(), Refusal> {
        let io = |error: std::io::Error| Refusal::Setup(format!("no temporary folder: {error}"));
        let inside = tempfile::tempdir().map_err(io)?;
        let outside = tempfile::tempdir().map_err(io)?;
        let decoy = outside.path().join("decoy");
        fs::write(&decoy, "decoy").map_err(io)?;
        let (workspace, scratch) = (inside.path().join("workspace"), inside.path().join("scratch"));
        fs::create_dir(&workspace).map_err(io)?;
        fs::create_dir(&scratch).map_err(io)?;
        let workspace = workspace.canonicalize().map_err(io)?;
        let view = View {
            start: Start::Command("if cat \"$DECOY\" >/dev/null 2>&1; then exit 3; fi".to_owned()),
            cwd: workspace.clone(),
            workspace,
            scratch: scratch.canonicalize().map_err(io)?,
            read_only: Vec::new(),
            settings: Vec::new(),
            env: vec![("DECOY".to_owned(), decoy.to_string_lossy().into_owned())],
            wall: Some(Duration::from_secs(10)),
        };
        let mut said = Vec::new();
        let result = self.execute(&view, &NetRequest::Closed, 2000, &StopFlag::default(), &mut |_, data| {
            said.extend_from_slice(data);
        })?;
        match result.end {
            RunEnd::Exited(0) => {}
            RunEnd::Exited(3) => {
                return Err(Refusal::NotAllowed("a file outside the folder stayed readable".to_owned()));
            }
            end => {
                return Err(Refusal::NotAllowed(format!(
                    "the test command failed: {end:?} {}",
                    String::from_utf8_lossy(&said).trim()
                )));
            }
        }
        platform::prove(&view, self.tool.as_deref())
    }
}

impl Sandbox for Isolated {
    fn probe(&self) -> Result<(), Refusal> {
        if self.real && PROVEN.load(Ordering::Relaxed) {
            return Ok(());
        }
        self.prove()?;
        if self.real {
            PROVEN.store(true, Ordering::Relaxed);
        }
        Ok(())
    }

    fn run(
        &self,
        policy: &SandboxPolicy,
        stop: &StopFlag,
        on_output: &mut dyn FnMut(StreamKind, &[u8]),
    ) -> Result<RunResult, Refusal> {
        self.probe()?;
        let view = view(policy)?;
        if stop.is_stopped() {
            return Ok(RunResult { end: RunEnd::Stopped, dropped_bytes: 0 });
        }
        self.execute(&view, policy.net(), policy.environment().limits.output_bytes, stop, on_output)
    }

    fn spawn(&self, policy: &GuestPolicy) -> Result<Running, Refusal> {
        self.probe()?;
        let view = guest_view(policy)?;
        let hosts = Some(policy.hosts()).filter(|hosts| !hosts.is_empty());
        let prepared = platform::prepare(&view, self.tool.as_deref(), hosts, Arc::clone(&self.dialer))?;
        client::start(Box::new(prepared), |prepared| &prepared.job)
    }
}

fn view(policy: &SandboxPolicy) -> Result<View, Refusal> {
    let environment = policy.environment();
    let home = std::env::var_os("HOME").and_then(|home| Path::new(&home).canonicalize().ok());
    let workspace = root(&environment.workspace, home.as_deref())?;
    let scratch = root(&environment.scratch, home.as_deref())?;
    if workspace.starts_with(&scratch) {
        return Err(Refusal::Setup("the workspace is inside the scratch folder".to_owned()));
    }
    let mut read_only = Vec::new();
    for path in &environment.read_only {
        // A folder that does not exist grants nothing.
        if path.exists() {
            read_only.push(root(path, home.as_deref())?);
        }
    }
    let cwd = policy.cwd().canonicalize().ok().filter(|cwd| cwd.starts_with(&workspace));
    let cwd = cwd.ok_or_else(|| Refusal::Setup("the working folder is not inside the workspace".to_owned()))?;
    Ok(View {
        start: Start::Command(policy.command().to_owned()),
        cwd,
        workspace,
        scratch,
        read_only,
        settings: Vec::new(),
        env: environment.env.clone(),
        wall: Some(environment.limits.wall),
    })
}

fn guest_view(policy: &GuestPolicy) -> Result<View, Refusal> {
    let environment = policy.environment();
    let home = environment.home.canonicalize();
    let home = home.map_err(|error| Refusal::Setup(format!("the home folder cannot be used: {error}")))?;
    let workspace = root(policy.workspace(), Some(&home))?;
    // The person approved this folder, not wherever a link has pointed it since.
    if workspace != policy.workspace() {
        return Err(Refusal::Setup("the working folder is not the one that was approved".to_owned()));
    }
    let scratch = root(&environment.scratch, Some(&home))?;
    if workspace.starts_with(&scratch) {
        return Err(Refusal::Setup("the workspace is inside the scratch folder".to_owned()));
    }
    let program = policy.program().canonicalize().ok().filter(|program| program.is_file());
    let program = program.ok_or_else(|| Refusal::Setup("the program of the agent was not found".to_owned()))?;
    if program.starts_with(&workspace) || program.starts_with(&scratch) {
        return Err(Refusal::Setup("the program of the agent lies in a folder it can change".to_owned()));
    }
    if classify(&program.to_string_lossy()) == PathClass::Secret {
        return Err(Refusal::Setup("the program of the agent lies among secrets".to_owned()));
    }
    let mut read_only = Vec::new();
    for path in environment.read_only.iter().filter(|path| path.exists()) {
        let real = root(path, Some(&home))?;
        if overlap(&real, &workspace) || overlap(&real, &scratch) || holds_secrets(&real, &home) {
            return Err(Refusal::Setup(format!("{} cannot be the runtime of an agent", real.display())));
        }
        read_only.push(real);
    }
    let settings = settings(policy.settings(), &home)?;
    for folder in &settings {
        if overlap(folder, &workspace) || overlap(folder, &scratch) || read_only.iter().any(|r| folder.starts_with(r)) {
            let why = format!("the settings folder {} overlaps another folder of the agent", folder.display());
            return Err(Refusal::Setup(why));
        }
    }
    read_only.push(program.clone());
    let env = guest_env(environment, if settings.is_empty() { &scratch } else { &home }, &scratch, policy.hosts());
    Ok(View {
        start: Start::Program { program, args: environment.args.clone() },
        cwd: workspace.clone(),
        workspace,
        scratch,
        read_only,
        settings,
        env,
        wall: None,
    })
}

/// `HOME` is the real one only when a settings folder below it was opened.
fn guest_env(environment: &GuestEnvironment, home: &Path, scratch: &Path, hosts: &[String]) -> Vec<(String, String)> {
    let ours = |name: &str| {
        let name = name.to_ascii_lowercase();
        ["home", "tmpdir", "node_use_env_proxy"].contains(&name.as_str()) || name.ends_with("_proxy")
    };
    let mut env: Vec<_> = environment.env.iter().filter(|(name, _)| !ours(name)).cloned().collect();
    env.push(("HOME".to_owned(), home.to_string_lossy().into_owned()));
    env.push(("TMPDIR".to_owned(), scratch.to_string_lossy().into_owned()));
    if !hosts.is_empty() {
        // Node's own `fetch` ignores the proxy variables without it.
        env.push(("NODE_USE_ENV_PROXY".to_owned(), "1".to_owned()));
    }
    env
}

/// The settings folders that exist, each judged again at the place where its links lead.
fn settings(asked: &[String], home: &Path) -> Result<Vec<PathBuf>, Refusal> {
    let mut all = Vec::new();
    for name in asked {
        let path = home.join(name);
        // A folder that does not exist grants nothing.
        if path.symlink_metadata().is_err() {
            continue;
        }
        let refused = |why: &str| Refusal::Setup(format!("the settings folder ~/{name} {why}"));
        let real = path.canonicalize().ok().filter(|real| real.is_dir());
        let real = real.ok_or_else(|| refused("is not a folder"))?;
        let below = real.strip_prefix(home).map_err(|_| refused("leads outside the home folder"))?;
        let below = below.to_str().ok_or_else(|| refused("has a name that cannot be checked"))?;
        check_settings(below).map_err(|why| refused(&format!("is not opened: {why}")))?;
        if holds_secrets(&real, home) {
            return Err(refused("leads to secrets or to Pahreba's data"));
        }
        all.push(root(&real, Some(home))?);
    }
    Ok(all)
}

fn overlap(one: &Path, other: &Path) -> bool {
    one.starts_with(other) || other.starts_with(one)
}

/// Is `real` a known place of secrets, inside one or around one, also when that place is a link?
fn holds_secrets(real: &Path, home: &Path) -> bool {
    SECRET_PLACES.iter().any(|place| {
        let place = home.join(place);
        overlap(real, &place.canonicalize().unwrap_or(place))
    })
}

/// Pahreba's own places that no sandbox may see: the sockets of sessions (`pahreba-host`), below the
/// home folder and below `/tmp` when that path would be too long for a socket; the gateway with its
/// tokens; the person's orders.
fn own_folders(home: Option<&Path>) -> impl Iterator<Item = PathBuf> {
    let real = |path: PathBuf| path.canonicalize().unwrap_or(path);
    let temporary =
        Path::new("/tmp").canonicalize().ok().map(|tmp| tmp.join(format!("pahreba-{}", supervisor::user())));
    // Resolved first, so that a `.pahreba` that is a link counts also before a folder in it exists.
    let kept = home.map(|home| real(home.join(".pahreba")));
    let kept = kept.into_iter().flat_map(|pahreba| ["sessions", "gateway", "orders"].map(|name| pahreba.join(name)));
    temporary.into_iter().chain(kept).map(real)
}

/// A folder that may be opened to a command: not the whole disk, not the home folder or above it,
/// not inside a folder of secrets.
fn root(path: &Path, home: Option<&Path>) -> Result<PathBuf, Refusal> {
    let real = path.canonicalize().map_err(|error| Refusal::Setup(format!("{}: {error}", path.display())))?;
    let too_wide = real.parent().is_none() || home.is_some_and(|home| home.starts_with(&real));
    if too_wide {
        return Err(Refusal::Setup(format!("{} is too wide to open to a command", real.display())));
    }
    if classify(&format!("{}/x", real.display())) == PathClass::Secret {
        return Err(Refusal::Setup(format!("{} is inside a folder of secrets", real.display())));
    }
    if own_folders(home).any(|own| overlap(&real, &own)) {
        return Err(Refusal::Setup(format!("{} holds Pahreba's sessions, gateway or orders", real.display())));
    }
    Ok(real)
}

/// The variables that send programs through the proxy.
pub(crate) fn proxy_env(env: &[(String, String)], port: u16) -> Vec<(String, String)> {
    let url = format!("http://127.0.0.1:{port}");
    let names = ["HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy"];
    let replaced = |name: &str| name.to_ascii_lowercase().ends_with("_proxy") && name != "NODE_USE_ENV_PROXY";
    let mut all: Vec<_> = env.iter().filter(|(name, _)| !replaced(name)).cloned().collect();
    all.extend(names.iter().map(|name| ((*name).to_owned(), url.clone())));
    all
}
