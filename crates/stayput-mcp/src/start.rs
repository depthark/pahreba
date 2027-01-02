//! Starting a server: the Guard asks the person, then the sandbox of guests holds it. There is no
//! other way in.

use std::{cell::RefCell, path::Path, rc::Rc, time::Duration};

use stayput_contracts::{Answer, Approver, DenyReason, Effect, Grade, Label, Preview};
use stayput_core::{Scratch, Workspace, run_environment};
use stayput_guard::{Context, GuestEnvironment, Refusal, Running, Sandbox, StopFlag, Verdict, decide};
use stayput_guests::AgentEntry;

use crate::client::{Client, Listed, Problem, Timings};

/// What a server is started with.
pub struct Launch<'a> {
    /// Name, program, arguments, hosts and settings folders, as the person added them.
    pub entry: &'a AgentEntry,
    /// The project of the task. A program inside it is refused, and the server never sees it.
    pub project: &'a Path,
    /// Variables for the server. None of them may hold a secret.
    pub env: Vec<(String, String)>,
    /// Keys from the key store, with the names of their variables. The person is told the names.
    pub keys: Vec<(String, String)>,
    pub timings: Timings,
}

#[derive(Debug)]
pub enum StartError {
    /// There is no sandbox here, so nothing was asked and nothing started.
    NoSandbox(Refusal),
    /// The program that is missing.
    Missing(String),
    /// The program lies in the project, where the model can change it.
    InProject,
    /// A settings folder is around the project or inside it.
    SeesProject,
    Refused,
    /// There is nobody to ask.
    Unavailable,
    Denied(DenyReason),
    Sandbox(Refusal),
    Failed(std::io::Error),
    Server(Problem),
}

/// A running server with its own empty folders. Dropping it kills everything it started.
pub struct Server {
    name: String,
    // Before the folders: the processes end first.
    client: Rc<RefCell<Client>>,
    pub(crate) listed: Listed,
    call_limit: Duration,
    _folders: Option<(Scratch, Scratch)>,
}

impl Server {
    /// Shakes hands with a server that already runs in the sandbox and reads its tools.
    ///
    /// # Errors
    /// [`StartError::Server`]; the server is stopped then.
    pub fn connect(name: &str, running: Running, timings: Timings, stop: &StopFlag) -> Result<Self, StartError> {
        Self::connect_with(name, running, Vec::new(), timings, stop)
    }

    /// Like [`Self::connect`]. The `keys` are cut out of everything the server says.
    ///
    /// # Errors
    /// As [`Self::connect`].
    pub fn connect_with(
        name: &str,
        running: Running,
        keys: Vec<String>,
        timings: Timings,
        stop: &StopFlag,
    ) -> Result<Self, StartError> {
        let mut client = Client::new(running, keys).map_err(StartError::Server)?;
        let listed = client.open(timings.start, stop).map_err(StartError::Server)?;
        let client = Rc::new(RefCell::new(client));
        Ok(Self { name: name.to_owned(), client, listed, call_limit: timings.call, _folders: None })
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn client(&self) -> Rc<RefCell<Client>> {
        Rc::clone(&self.client)
    }

    pub(crate) fn call_limit(&self) -> Duration {
        self.call_limit
    }
}

/// Asks, starts and connects.
///
/// # Errors
/// See [`StartError`]. Nothing of the server is left running then.
pub fn start(
    launch: Launch<'_>,
    approver: &mut dyn Approver,
    sandbox: &dyn Sandbox,
    stop: &StopFlag,
) -> Result<Server, StartError> {
    let Launch { entry, project, env, keys, timings } = launch;
    // Before the question: a yes that cannot be followed is not asked for.
    sandbox.probe().map_err(StartError::NoSandbox)?;
    let temporary = || Scratch::new().map_err(StartError::Failed);
    // Two of them: the folder it works in stays empty, its home and temporary files go elsewhere.
    let (folder, scratch) = (temporary()?, temporary()?);
    let workspace = Workspace::open(folder.path()).map_err(StartError::Failed)?;
    let tools = run_environment(&workspace, scratch.path());
    let path = tools.env.iter().find(|(name, _)| name == "PATH").map_or("", |(_, value)| value).to_owned();
    let program = entry.installed(path.as_ref()).map_err(StartError::Missing)?;
    let home = std::env::home_dir().ok_or_else(|| StartError::Failed(std::io::ErrorKind::NotFound.into()))?;
    apart_from(project, &program, &home, &entry.settings)?;
    let effect = Effect::StartGuest {
        agent: format!("mcp:{}", entry.name),
        program: program.to_string_lossy().into_owned(),
        folder: workspace.resolve(".").map_err(StartError::Failed)?,
        settings: entry.settings.clone(),
        hosts: entry.hosts.clone(),
        keys: keys.iter().map(|(name, _)| name.clone()).collect(),
    };
    let command: Vec<&str> =
        std::iter::once(entry.program.as_str()).chain(entry.args.iter().map(String::as_str)).collect();
    let preview = Preview { added: command.join(" "), ..Preview::default() };
    // Nothing foreign was read: the person chose the server.
    let context = Context { label: Label::USER, user_urls: &[], grade: Grade::A };
    let permit = match decide(&context, effect) {
        Verdict::Ask(pending) => {
            let (answer, permit) = pending.ask(approver, &preview);
            match (answer, permit) {
                (Answer::Unavailable, _) => return Err(StartError::Unavailable),
                (_, permit) => permit.ok_or(StartError::Refused)?,
            }
        }
        Verdict::Deny { reason, .. } => return Err(StartError::Denied(reason)),
        Verdict::Allow(permit) => permit,
    };
    let environment = GuestEnvironment {
        home,
        scratch: scratch.path().to_path_buf(),
        args: entry.args.clone(),
        read_only: tools.read_only,
        env: env.into_iter().chain(keys.iter().cloned()).chain([("PATH".to_owned(), path)]).collect(),
    };
    let policy = permit.guest_policy(&environment).ok_or(StartError::Denied(DenyReason::UnknownTool))?;
    let running = sandbox.spawn(&policy).map_err(StartError::Sandbox)?;
    let server = {
        let keys = keys.into_iter().map(|(_, key)| key).collect();
        Server::connect_with(&entry.name, running, keys, timings, stop)?
    };
    Ok(Server { _folders: Some((folder, scratch)), ..server })
}

/// The server and the project must not meet: the model writes in the project, and the server must
/// not read it. The sandbox compares only with the empty folder, so this is checked here.
fn apart_from(project: &Path, program: &Path, home: &Path, settings: &[String]) -> Result<(), StartError> {
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let project = real(project);
    // One folder can have two real paths, as below `/System/Volumes/Data` on macOS.
    let below = |path: &Path| path.ancestors().any(|above| above == project || is_same(above, &project));
    // Where it is named and where it leads: a link in the project can be pointed elsewhere.
    let named = program.parent().zip(program.file_name()).map(|(folder, name)| real(folder).join(name));
    if below(&real(program)) || named.is_some_and(|named| below(&named)) {
        return Err(StartError::InProject);
    }
    let meets = |folder: &String| {
        let folder = real(&home.join(folder));
        below(&folder) || project.ancestors().any(|above| above == folder || is_same(above, &folder))
    };
    if settings.iter().any(meets) { Err(StartError::SeesProject) } else { Ok(()) }
}

#[cfg(unix)]
fn is_same(one: &Path, other: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let id = |path: &Path| path.metadata().ok().map(|meta| (meta.dev(), meta.ino()));
    id(one).is_some_and(|one| Some(one) == id(other))
}

/// No server is started where this is asked: there is no sandbox for it.
#[cfg(not(unix))]
fn is_same(_one: &Path, _other: &Path) -> bool {
    false
}
