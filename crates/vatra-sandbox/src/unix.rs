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

use vatra_contracts::{NetRequest, PathClass};
use vatra_guard::{Refusal, RunEnd, RunResult, Sandbox, SandboxPolicy, StopFlag, StreamKind, classify};

use crate::{
    client,
    proxy::{Dialer, Internet},
    supervisor::STARTED,
};

#[cfg(target_os = "linux")]
use crate::linux as platform;
#[cfg(target_os = "macos")]
use crate::seatbelt as platform;

/// What a command may see, with every path resolved.
pub(crate) struct View {
    pub(crate) command: String,
    pub(crate) cwd: PathBuf,
    pub(crate) workspace: PathBuf,
    pub(crate) scratch: PathBuf,
    pub(crate) read_only: Vec<PathBuf>,
    pub(crate) env: Vec<(String, String)>,
    pub(crate) wall: Duration,
}

/// One shell for the marker and the command: the first line closes the input and writes the
/// marker, and a shell runs a line before it reads the next, also one with a syntax error.
pub(crate) fn shell(command: &str) -> [OsString; 4] {
    let script = format!("exec </dev/null; printf '\\{STARTED:03o}' >&2\n{command}");
    ["/bin/sh".into(), "-c".into(), "--".into(), script.into()]
}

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
            command: "if cat \"$DECOY\" >/dev/null 2>&1; then exit 3; fi".to_owned(),
            cwd: workspace.clone(),
            workspace,
            scratch: scratch.canonicalize().map_err(io)?,
            read_only: Vec::new(),
            env: vec![("DECOY".to_owned(), decoy.to_string_lossy().into_owned())],
            wall: Duration::from_secs(10),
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
        command: policy.command().to_owned(),
        cwd,
        workspace,
        scratch,
        read_only,
        env: environment.env.clone(),
        wall: environment.limits.wall,
    })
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
    Ok(real)
}

/// The variables that send programs through the proxy.
pub(crate) fn proxy_env(env: &[(String, String)], port: u16) -> Vec<(String, String)> {
    let url = format!("http://127.0.0.1:{port}");
    let names = ["HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy"];
    let mut all: Vec<_> =
        env.iter().filter(|(name, _)| !name.to_ascii_lowercase().ends_with("_proxy")).cloned().collect();
    all.extend(names.iter().map(|name| ((*name).to_owned(), url.clone())));
    all
}
