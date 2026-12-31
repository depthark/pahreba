//! Another agent (Claude Code, Codex, Pi) in a session. It decides by itself, so the person is asked
//! once, before it starts, and the sandbox holds it from then on.

use std::{
    collections::BTreeMap,
    env, fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::Arc,
};

use vatra_contracts::{Body, Effect, Exit, Grade, Label, Preview, Session, SessionEvent, SessionInfo};
use vatra_core::{Workspace, run_environment};
use vatra_guard::{Context, GuestEnvironment, Verdict, decide};
use vatra_guests::{AgentEntry, Guest, GuestOptions, known_agents};

use crate::{
    App,
    lang::Arg,
    safe::safe,
    session_task::{SessionApprover, failed},
};

/// The word before the agent's own session id in `SessionInfo::resume`.
pub const AGAIN: &str = "--agent-session";

/// Variables of the person that an agent in the sandbox gets. None of them holds a secret.
const PLAIN: &[&str] = &["LANG", "LC_ALL", "LC_CTYPE", "TZ", "USER", "LOGNAME"];

pub struct GuestBody {
    pub app: App,
    pub agent: AgentEntry,
    pub folder: PathBuf,
    pub first: Option<String>,
    /// The agent's own id of a conversation to go on with.
    pub again: Option<String>,
    /// `false` only when the person said so at the terminal.
    pub sandbox: bool,
}

/// The person's variables that a program in the sandbox of guests gets.
pub fn plain_variables() -> Vec<(String, String)> {
    PLAIN.iter().filter_map(|name| Some(((*name).to_owned(), env::var(name).ok()?))).collect()
}

/// The agent's own id of the conversation of a session that is over.
pub fn conversation(info: &SessionInfo) -> Option<String> {
    let mut words = info.resume.as_deref()?.iter();
    words.next().filter(|word| *word == AGAIN)?;
    words.next().cloned()
}

/// Hosts that the person added to an agent, by its name.
type Hosts = BTreeMap<String, Vec<String>>;

fn hosts_file(app: &App) -> Result<PathBuf, String> {
    Ok(app.home.as_ref().ok_or_else(|| app.lang.t("no-home"))?.join("agents.json"))
}

fn added(app: &App) -> Result<Hosts, String> {
    let path = hosts_file(app)?;
    match fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display())),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Hosts::new()),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

/// An agent that Vatra knows, with the hosts that the person added.
pub fn entry(app: &App, name: &str) -> Result<AgentEntry, String> {
    let known = known_agents();
    let names = || known.iter().map(|entry| entry.name.as_str()).collect::<Vec<_>>().join(", ");
    let mut entry =
        known.iter().find(|entry| entry.name == name).cloned().ok_or_else(|| {
            app.lang.with("guest-unknown", &[("name", Arg::Text(name)), ("known", Arg::Text(&names()))])
        })?;
    for host in added(app)?.remove(name).unwrap_or_default() {
        if !entry.hosts.contains(&host) {
            entry.hosts.push(host);
        }
    }
    entry.check()?;
    Ok(entry)
}

fn not_started(app: &App, why: &str) -> String {
    app.lang.about("guest-not-started", "why", why)
}

fn missing(app: &App, program: &str) -> String {
    not_started(app, &app.lang.about("guest-missing", "name", program))
}

/// Whether the agent and its adapter are there, asked before anything is started. The `PATH` is the
/// one the session will use: the commands' own in the sandbox, the person's without it.
pub fn installed(app: &App, agent: &AgentEntry, folder: &Path, sandbox: bool) -> Result<(), String> {
    let path = if sandbox {
        let why = |error: &dyn std::fmt::Display| not_started(app, &safe(&error.to_string(), false));
        let workspace = Workspace::open(folder).map_err(|error| why(&error))?;
        let scratch = tempfile::Builder::new().prefix("vatra-").tempdir().map_err(|error| why(&error))?;
        let tools = run_environment(&workspace, scratch.path());
        tools.env.into_iter().find(|(name, _)| name == "PATH").map_or_else(Default::default, |(_, value)| value.into())
    } else {
        env::var_os("PATH").unwrap_or_default()
    };
    agent.installed(&path).map(drop).map_err(|program| missing(app, &program))
}

/// Keeps more hosts for this agent. The question before each start shows them all.
pub fn remember(app: &App, mut entry: AgentEntry, hosts: Vec<String>) -> Result<(), String> {
    entry.hosts.clone_from(&hosts);
    entry.check()?;
    let mut all = added(app)?;
    let of_agent = all.entry(entry.name).or_default();
    of_agent.extend(hosts);
    of_agent.sort();
    of_agent.dedup();
    let text = serde_json::to_string_pretty(&all).map_err(|error| error.to_string())?;
    let path = hosts_file(app)?;
    let new = path.with_extension("new");
    let folder = path.parent().ok_or("no folder")?;
    vatra_host::private_folder(folder).map_err(|error| error.to_string())?;
    fs::write(&new, text).and_then(|()| fs::rename(&new, &path)).map_err(|error| format!("{}: {error}", path.display()))
}

impl Body for GuestBody {
    fn run(self: Box<Self>, session: Arc<dyn Session>) -> Exit {
        // Home and temporary folder of the agent. Removed when it ends.
        let scratch = match tempfile::Builder::new().prefix("vatra-").tempdir() {
            Ok(scratch) => scratch,
            Err(error) => return failed(session.as_ref(), &error.to_string()),
        };
        match self.start(session.as_ref(), scratch.path()) {
            Ok(Some(guest)) => Box::new(guest).run(session),
            Ok(None) => {
                let text = self.app.lang.t("guest-refused");
                session.emit(SessionEvent::Vatra { text, error: false });
                Exit::Done
            }
            Err(message) => failed(session.as_ref(), &message),
        }
    }
}

impl GuestBody {
    fn options(&self, env: Vec<(String, String)>) -> GuestOptions {
        let mut options = GuestOptions::new(self.agent.clone(), self.folder.clone(), env);
        options.first_message.clone_from(&self.first);
        options.sandbox = self.sandbox;
        options.resume.clone_from(&self.again);
        options.resume_command = vec![AGAIN.to_owned()];
        options
    }

    /// `None`: the person refused.
    fn start(&self, session: &dyn Session, scratch: &Path) -> Result<Option<Guest>, String> {
        let why = |detail: &str| not_started(&self.app, detail);
        if !self.sandbox {
            session.emit(SessionEvent::Vatra { text: self.app.lang.t("guest-unprotected"), error: false });
            // The agent runs as if the person had started it, with everything the person can do.
            let env =
                env::vars_os().filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)));
            return Guest::new(self.options(env.collect())).map(Some).map_err(|error| why(&error.to_string()));
        }
        let workspace = Workspace::open(&self.folder).map_err(|error| why(&error.to_string()))?;
        let tools = run_environment(&workspace, scratch);
        let path = tools.env.iter().find(|(name, _)| name == "PATH").map_or("", |(_, value)| value);
        let program = self.agent.installed(path.as_ref());
        let program = program.map_err(|name| missing(&self.app, &name))?;
        let home = env::home_dir().ok_or_else(|| self.app.lang.t("no-home"))?;
        let effect = Effect::StartGuest {
            agent: self.agent.name.clone(),
            program: program.to_string_lossy().into_owned(),
            folder: workspace.resolve(".").map_err(|error| why(&error.to_string()))?,
            settings: self.agent.settings.clone(),
            hosts: self.agent.hosts.clone(),
        };
        // Nothing foreign was read: the person chose the agent.
        let context = Context { label: Label::USER, user_urls: &[], grade: Grade::A };
        let permit = match decide(&context, effect) {
            Verdict::Ask(pending) => pending.ask(&mut SessionApprover(session), &Preview::default()).1,
            Verdict::Deny { reason, .. } => return Err(why(&self.app.lang.deny(reason))),
            Verdict::Allow(permit) => Some(permit),
        };
        let Some(permit) = permit else { return Ok(None) };
        let mut variables = plain_variables();
        variables.push(("PATH".to_owned(), path.to_owned()));
        let environment = GuestEnvironment {
            home,
            scratch: scratch.to_path_buf(),
            args: self.agent.args.clone(),
            read_only: tools.read_only,
            env: variables,
        };
        let policy = permit.guest_policy(&environment).ok_or_else(|| why("no policy"))?;
        let running = vatra_sandbox::system().spawn(&policy).map_err(|refusal| {
            why(&format!("{}. {}", self.app.lang.refusal(&refusal), self.app.lang.t("run-doctor")))
        })?;
        Guest::sandboxed(self.options(Vec::new()), running).map(Some).map_err(|error| why(&error.to_string()))
    }
}
