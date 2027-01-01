//! The [`Body`] of a guest session: one loop that takes what the agent says, what the person
//! types and what the person answers.
//!
//! Messages of the person while the agent works: `When::Now` cancels the turn and sends the
//! message as the next one (ACP has no way to add to a running turn). An agent that ignores the
//! cancel gets it when the turn ends. `When::Later` waits for the end of the turn. While a
//! question is open nothing is cancelled: the answer comes first.

use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};

use pahreba_contracts::{
    Answer, Body, Exit, Failure, Session, SessionEvent, SessionKind, SessionState, UiEvent,
    session::{Input, When},
};
use pahreba_guard::Running;
use serde_json::{Value, json};

use crate::{
    agents::AgentEntry,
    ask::Permission,
    clean,
    process::{Process, Read1},
    updates::{Updates, model, string},
};

const MAX_QUEUE: usize = 100;

/// The words, and the tag with which the client knows them again.
type Message = (String, Option<String>);

const MAX_QUESTIONS: usize = 16;
/// Lines that are not messages. An agent that only writes those does not speak the protocol.
const MAX_NONSENSE: usize = 1000;
/// Pahreba's own messages in one turn: an agent can provoke them, and they are saved too.
const MAX_REPORTS: usize = 20;
const AUTH_REQUIRED: i64 = -32000;

#[derive(Clone, Copy, Debug)]
pub struct Timings {
    /// Until the agent is ready for the first message.
    pub start: Duration,
    /// For the answer to a cancel when the session is stopped.
    pub cancel: Duration,
    /// For the agent to end after its input is closed.
    pub exit: Duration,
}

impl Default for Timings {
    fn default() -> Self {
        Self { start: Duration::from_secs(60), cancel: Duration::from_secs(5), exit: Duration::from_secs(3) }
    }
}

#[derive(Clone, Debug)]
pub struct GuestOptions {
    pub agent: AgentEntry,
    pub folder: PathBuf,
    pub first_message: Option<String>,
    /// `true`: the agent already runs in the sandbox, see [`Guest::sandboxed`]. `false` only on
    /// the person's word.
    pub sandbox: bool,
    /// The whole environment of an agent that runs without a sandbox.
    pub env: Vec<(String, String)>,
    /// The agent's session id of a conversation to go on with.
    pub resume: Option<String>,
    /// Command that starts this guest again; the session id is added. Empty: none is published.
    pub resume_command: Vec<String>,
    pub timings: Timings,
}

impl GuestOptions {
    #[must_use]
    pub fn new(agent: AgentEntry, folder: PathBuf, env: Vec<(String, String)>) -> Self {
        Self {
            agent,
            folder,
            env,
            first_message: None,
            sandbox: true,
            resume: None,
            resume_command: Vec::new(),
            timings: Timings::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum GuestError {
    #[error("no sandbox was given for this guest, so nothing was started")]
    NoSandbox,
    #[error("this agent entry cannot be used: {0}")]
    BadAgent(&'static str),
    #[error("{0} is not installed, or it is not in PATH")]
    NotInstalled(String),
    #[error("the folder cannot be used")]
    BadFolder,
    #[error("the conversation to go on with has an id that cannot be used")]
    BadResume,
}

/// A guest agent that is ready to start.
#[derive(Debug)]
pub struct Guest {
    options: GuestOptions,
    folder: PathBuf,
    start: Start,
}

#[derive(Debug)]
enum Start {
    /// The program that was found in `PATH`.
    Own(PathBuf),
    Sandbox(Running),
}

impl Guest {
    /// A guest without a sandbox: checks everything that can be checked without starting it.
    ///
    /// # Errors
    /// See [`GuestError`].
    pub fn new(options: GuestOptions) -> Result<Self, GuestError> {
        // First: a request for a sandbox must never end in a process outside of one.
        if options.sandbox {
            return Err(GuestError::NoSandbox);
        }
        let folder = checked(&options)?;
        let path = options.env.iter().find(|(name, _)| name == "PATH").map_or("", |(_, value)| value);
        let program = options.agent.installed(path.as_ref()).map_err(GuestError::NotInstalled)?;
        // A project must not bring its own "agent" through an entry of PATH.
        if program.canonicalize().is_ok_and(|real| real.starts_with(&folder)) {
            return Err(GuestError::BadAgent("its program lies in the folder of the session"));
        }
        Ok(Self { options, folder, start: Start::Own(program) })
    }

    /// A guest that `Sandbox::spawn` has started in `options.folder`. Its program, arguments and
    /// environment are those of the sandbox's policy, not of the options.
    ///
    /// # Errors
    /// See [`GuestError`]. The guest is stopped then.
    pub fn sandboxed(options: GuestOptions, running: Running) -> Result<Self, GuestError> {
        if !options.sandbox {
            return Err(GuestError::BadAgent("a sandboxed agent was given although none was asked for"));
        }
        let folder = checked(&options)?;
        Ok(Self { options, folder, start: Start::Sandbox(running) })
    }
}

/// What holds for every guest. Returns the real folder.
fn checked(options: &GuestOptions) -> Result<PathBuf, GuestError> {
    options.agent.check().map_err(GuestError::BadAgent)?;
    if options.resume.as_deref().is_some_and(|id| !clean::is_id(id)) {
        return Err(GuestError::BadResume);
    }
    let folder = options.folder.canonicalize().ok().filter(|folder| folder.is_dir());
    folder.ok_or(GuestError::BadFolder)
}

enum Event {
    Agent(Read1),
    Person(Input),
    /// The number of the question it answers.
    Answer(u64, Answer),
}

/// The one request of ours that the agent has not answered yet.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Call {
    Initialize,
    NewSession,
    /// `session/load` replays the old conversation, which the history already has.
    Load,
    Resume,
    Prompt,
}

struct Run {
    session: Arc<dyn Session>,
    options: GuestOptions,
    folder: PathBuf,
    events: SyncSender<Event>,
    process: Process,
    call: Option<(u64, Call)>,
    next_id: u64,
    session_id: String,
    ready: bool,
    cancel_sent: bool,
    now: Vec<Message>,
    later: VecDeque<Message>,
    updates: Updates,
    questions: VecDeque<Permission>,
    /// The number of the question that is with the person.
    asking: Option<u64>,
    asked: u64,
    state: Option<SessionState>,
    nonsense: usize,
    said_too_long: bool,
    reports: usize,
    /// The agent does not take its input any more.
    broken: bool,
}

impl Body for Guest {
    fn run(self: Box<Self>, session: Arc<dyn Session>) -> Exit {
        let Self { options, folder, start } = *self;
        let (events, inbox) = sync_channel(64);
        let started = match start {
            Start::Own(program) => {
                Process::start(&program, &options.agent.args, &folder, &options.env, events.clone(), Event::Agent)
            }
            Start::Sandbox(running) => Process::sandboxed(running, events.clone(), Event::Agent),
        };
        let process = match started {
            Ok(process) => process,
            Err(error) => {
                report(&*session, &format!("the agent did not start: {error}"));
                return Exit::Error;
            }
        };
        let done = Arc::new(AtomicBool::new(false));
        let person = listen(Arc::clone(&session), events.clone(), Arc::clone(&done));
        let mut run = Run::new(session, options, folder, events, process);
        let exit = run.work(&inbox);
        done.store(true, Ordering::SeqCst);
        // A thread that waits for room in the channel is released by this.
        drop(inbox);
        let _ = person.join();
        exit
    }
}

/// `Session::next` blocks, so it has its own thread.
fn listen(session: Arc<dyn Session>, events: SyncSender<Event>, done: Arc<AtomicBool>) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        while !done.load(Ordering::SeqCst) && !session.stopping() {
            if let Some(input) = session.next(Duration::from_millis(100))
                && events.send(Event::Person(input)).is_err()
            {
                break;
            }
        }
    })
}

/// Pahreba's own words, kept apart from the text of the agent.
fn report(session: &dyn Session, what: &str) {
    let failure = Failure::Other { detail: what.to_owned() };
    session.emit(SessionEvent::Task { event: UiEvent::from(failure) });
}

/// Why the loop ended.
enum End {
    Stopped,
    /// The agent closed its output.
    Closed,
    /// We cannot go on with it; the reason is already reported.
    Broken,
}

impl Run {
    fn new(
        session: Arc<dyn Session>,
        options: GuestOptions,
        folder: PathBuf,
        events: SyncSender<Event>,
        process: Process,
    ) -> Self {
        let now = options.first_message.clone().map(|text| (text, None)).into_iter().collect();
        Self {
            session,
            options,
            folder,
            events,
            process,
            call: None,
            next_id: 0,
            session_id: String::new(),
            ready: false,
            cancel_sent: false,
            now,
            later: VecDeque::new(),
            updates: Updates::default(),
            questions: VecDeque::new(),
            asking: None,
            asked: 0,
            state: None,
            nonsense: 0,
            said_too_long: false,
            reports: 0,
            broken: false,
        }
    }

    fn work(&mut self, inbox: &Receiver<Event>) -> Exit {
        let kind = SessionKind::Guest { agent: self.options.agent.name.clone(), sandboxed: self.options.sandbox };
        self.session.update(&mut |info| info.kind = kind.clone());
        self.set_state(SessionState::Working);
        let capabilities = json!({
            "protocolVersion": 1,
            // Nothing: no file system and no terminal of ours.
            "clientCapabilities": {},
            "clientInfo": { "name": "pahreba", "version": env!("CARGO_PKG_VERSION") },
        });
        self.request(Call::Initialize, "initialize", capabilities);
        let deadline = Instant::now() + self.options.timings.start;
        let end = loop {
            if self.session.stopping() {
                break End::Stopped;
            }
            if !self.ready && Instant::now() >= deadline {
                self.report("the agent did not get ready in time");
                break End::Broken;
            }
            let event = match inbox.recv_timeout(Duration::from_millis(50)) {
                Ok(event) => event,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => break End::Closed,
            };
            if let Some(end) = self.take(event) {
                break end;
            }
            if self.broken {
                break End::Broken;
            }
        };
        self.finish(end, inbox)
    }

    fn take(&mut self, event: Event) -> Option<End> {
        match event {
            Event::Agent(Read1::Line(line)) => return self.message(&line),
            Event::Agent(Read1::TooLong) => {
                if !std::mem::replace(&mut self.said_too_long, true) {
                    self.report("a message of the agent was too long and was dropped");
                }
            }
            Event::Agent(Read1::Closed) => return Some(End::Closed),
            Event::Person(Input::Say { text, when, tag }) => self.said((text, tag), when),
            // Keys and sizes are for terminals.
            Event::Person(_) => {}
            Event::Answer(number, answer) => self.answered(number, answer),
        }
        None
    }

    fn finish(&mut self, end: End, inbox: &Receiver<Event>) -> Exit {
        if matches!(end, End::Stopped) {
            self.cancel();
            let deadline = Instant::now() + self.options.timings.cancel;
            // Wait for the answer to the cancel, so that the agent can save its conversation.
            while self.call.is_some_and(|(_, call)| call == Call::Prompt) && Instant::now() < deadline {
                if let Ok(Event::Agent(read)) = inbox.recv_timeout(Duration::from_millis(20))
                    && (read == Read1::Closed || self.take(Event::Agent(read)).is_some())
                {
                    break;
                }
            }
        }
        let status = self.process.end(self.options.timings.exit);
        for event in self.updates.unfinished() {
            self.session.emit(event);
        }
        let exit = match end {
            End::Stopped => Exit::Interrupted,
            End::Closed if self.ready && self.call.is_none() && status == Some(true) => Exit::Done,
            End::Closed => {
                let program = clean::line(&self.options.agent.program, 200);
                self.report(&format!("the agent ended by itself; run {program} in a terminal to see why"));
                Exit::Error
            }
            End::Broken => Exit::Error,
        };
        self.set_state(if exit == Exit::Error { SessionState::Error } else { SessionState::Done });
        exit
    }

    fn report(&mut self, what: &str) {
        self.reports += 1;
        if self.reports <= MAX_REPORTS {
            report(&*self.session, what);
        }
    }

    fn set_state(&mut self, state: SessionState) {
        if self.state.replace(state) != Some(state) {
            self.session.update(&mut |info| info.state = state);
            self.session.emit(SessionEvent::State { state });
        }
    }

    fn send(&mut self, message: &Value) {
        if !self.broken && !self.process.send(message) {
            self.broken = true;
            self.report("the agent does not take messages any more");
        }
    }

    fn request(&mut self, call: Call, method: &str, params: Value) {
        self.next_id += 1;
        self.call = Some((self.next_id, call));
        self.send(&json!({ "jsonrpc": "2.0", "id": self.next_id, "method": method, "params": params }));
    }

    fn said(&mut self, message: Message, when: When) {
        if self.now.len() + self.later.len() >= MAX_QUEUE {
            self.report("too many messages wait; this one was not kept");
            return;
        }
        match when {
            When::Now => self.now.push(message),
            When::Later => self.later.push_back(message),
        }
        self.go_on();
    }

    /// Sends what waits, or cancels the turn when something cannot wait.
    fn go_on(&mut self) {
        if !self.ready {
            return;
        }
        match self.call {
            Some((_, Call::Prompt)) if !self.now.is_empty() && self.questions.is_empty() => self.cancel(),
            Some(_) => {}
            None => {
                let messages = if self.now.is_empty() {
                    self.later.pop_front().into_iter().collect()
                } else {
                    std::mem::take(&mut self.now)
                };
                if !messages.is_empty() {
                    self.prompt(messages);
                }
            }
        }
    }

    fn prompt(&mut self, messages: Vec<Message>) {
        self.updates.new_turn();
        self.cancel_sent = false;
        self.reports = 0;
        let prompt: Vec<_> = messages.iter().map(|(text, _)| json!({ "type": "text", "text": text })).collect();
        for (text, tag) in messages {
            self.session.emit(SessionEvent::Said { text, tag });
        }
        self.set_state(SessionState::Working);
        let params = json!({ "sessionId": self.session_id, "prompt": prompt });
        self.request(Call::Prompt, "session/prompt", params);
    }

    fn cancel(&mut self) {
        // A question that is open is answered with "cancelled", as the protocol demands.
        for question in std::mem::take(&mut self.questions) {
            self.send(&question.response(Answer::Unavailable));
        }
        if self.cancel_sent || !matches!(self.call, Some((_, Call::Prompt))) {
            return;
        }
        self.cancel_sent = true;
        let params = json!({ "sessionId": self.session_id });
        self.send(&json!({ "jsonrpc": "2.0", "method": "session/cancel", "params": params }));
    }

    fn message(&mut self, line: &[u8]) -> Option<End> {
        let parsed = serde_json::from_slice::<Value>(line).ok().filter(Value::is_object);
        let Some(message) = parsed else {
            self.nonsense += 1;
            if self.nonsense > MAX_NONSENSE {
                self.report("the program does not speak the Agent Client Protocol");
                return Some(End::Broken);
            }
            return None;
        };
        let id = message.get("id").cloned();
        let params = message.get("params").unwrap_or(&Value::Null);
        match (string(&message, "method"), id) {
            (Some("session/update"), None) => self.update(params),
            (Some("session/request_permission"), Some(id)) => self.permission(id, params),
            (Some(_), Some(id)) => {
                let error = json!({ "code": -32601, "message": "method not found" });
                self.send(&json!({ "jsonrpc": "2.0", "id": id, "error": error }));
            }
            // Unknown notifications are ignored.
            (Some(_), None) => {}
            (None, Some(id)) => return self.response(&id, &message),
            (None, None) => {}
        }
        None
    }

    fn ours(&self, params: &Value) -> bool {
        string(params, "sessionId") == Some(self.session_id.as_str())
    }

    fn update(&mut self, params: &Value) {
        if !self.ready || !self.ours(params) {
            return;
        }
        let change = self.updates.take(params.get("update").unwrap_or(&Value::Null));
        for event in change.events {
            self.session.emit(event);
        }
        if change.title.is_some() || change.model.is_some() {
            self.session.update(&mut |info| {
                if let Some(title) = &change.title {
                    info.title = Some(title.clone());
                }
                if let Some(model) = &change.model {
                    info.model = Some(model.clone());
                }
            });
        }
    }

    fn permission(&mut self, id: Value, params: &Value) {
        let tool = params.get("toolCall").and_then(|call| self.updates.tool(call));
        self.asked += 1;
        let permission = Permission::new(self.asked, id, tool.map(|(_, tool)| tool).unwrap_or_default(), params);
        let turn = matches!(self.call, Some((_, Call::Prompt))) && !self.cancel_sent;
        if !turn || !self.ours(params) || self.questions.len() >= MAX_QUESTIONS {
            self.send(&permission.response(Answer::Unavailable));
            return;
        }
        if let Some(why) = permission.refused_without_asking() {
            let title = clean::line(&permission.tool.title, 200);
            self.report(&format!("refused without asking, because {why}: {title}"));
            self.send(&permission.response(Answer::Refused));
            return;
        }
        self.questions.push_back(permission);
        self.ask_next();
    }

    /// One question at a time. The thread stays behind until the person or the stop answers.
    fn ask_next(&mut self) {
        let Some((number, question)) = self.questions.front().map(|first| (first.number, first.question())) else {
            return;
        };
        if self.asking.is_some() {
            return;
        }
        self.asking = Some(number);
        self.set_state(SessionState::Blocked);
        let (session, events) = (Arc::clone(&self.session), self.events.clone());
        thread::spawn(move || {
            // Nobody listens any more when the session has ended.
            let _ = events.send(Event::Answer(number, session.ask(question)));
        });
    }

    fn answered(&mut self, number: u64, answer: Answer) {
        self.asking = None;
        // The turn may have ended meanwhile. An answer counts only for the question it was given to.
        if self.questions.front().is_some_and(|first| first.number == number)
            && let Some(question) = self.questions.pop_front()
        {
            self.send(&question.response(answer));
        }
        if self.questions.is_empty() {
            if matches!(self.call, Some((_, Call::Prompt))) {
                self.set_state(SessionState::Working);
            }
            self.go_on();
        } else {
            self.ask_next();
        }
    }

    fn response(&mut self, id: &Value, message: &Value) -> Option<End> {
        let (sent, call) = self.call?;
        if id.as_u64() != Some(sent) {
            return None;
        }
        self.call = None;
        if let Some(error) = message.get("error") {
            return self.failed(call, error);
        }
        let result = message.get("result").unwrap_or(&Value::Null);
        match call {
            Call::Initialize => return self.open(result),
            Call::NewSession => {
                let Some(id) = string(result, "sessionId").filter(|id| id.len() <= 1024) else {
                    self.report("the agent gave no session id");
                    return Some(End::Broken);
                };
                self.session_id = id.to_owned();
                self.opened(result);
            }
            Call::Load | Call::Resume => self.opened(result),
            Call::Prompt => self.turn_ended(string(result, "stopReason").unwrap_or_default()),
        }
        None
    }

    fn failed(&mut self, call: Call, error: &Value) -> Option<End> {
        if error.get("code").and_then(Value::as_i64) == Some(AUTH_REQUIRED) {
            let program = clean::line(&self.options.agent.program, 200);
            self.report(&format!("the agent is not logged in; log in with {program} in a terminal"));
        } else {
            let said = clean::line(string(error, "message").unwrap_or("no reason given"), 500);
            self.report(&format!("the agent answered with an error: {said}"));
        }
        if call != Call::Prompt {
            return Some(End::Broken);
        }
        self.turn_ended("");
        None
    }

    /// The answer to `initialize`: check the version and open a conversation.
    fn open(&mut self, result: &Value) -> Option<End> {
        if result.get("protocolVersion").and_then(Value::as_u64) != Some(1) {
            self.report("the agent speaks another version of the Agent Client Protocol than 1");
            return Some(End::Broken);
        }
        let folder = path_text(&self.folder);
        let Some(old) = self.options.resume.clone() else {
            let params = json!({ "cwd": folder, "mcpServers": [] });
            self.request(Call::NewSession, "session/new", params);
            return None;
        };
        let capabilities = result.get("agentCapabilities").unwrap_or(&Value::Null);
        let resume = capabilities.pointer("/sessionCapabilities/resume").is_some_and(Value::is_object);
        let load = capabilities.get("loadSession").and_then(Value::as_bool) == Some(true);
        let (call, method) = match (resume, load) {
            (true, _) => (Call::Resume, "session/resume"),
            (false, true) => (Call::Load, "session/load"),
            (false, false) => {
                self.report("this agent cannot go on with an earlier conversation");
                return Some(End::Broken);
            }
        };
        self.session_id.clone_from(&old);
        self.request(call, method, json!({ "sessionId": old, "cwd": folder, "mcpServers": [] }));
        None
    }

    fn opened(&mut self, result: &Value) {
        self.ready = true;
        let model = model(result);
        let again = (clean::is_id(&self.session_id) && !self.options.resume_command.is_empty()).then(|| {
            let mut command = self.options.resume_command.clone();
            command.push(self.session_id.clone());
            command
        });
        self.session.update(&mut |info| {
            info.model.clone_from(&model);
            info.resume.clone_from(&again);
        });
        // Idle would ask the person for a message, but the first one is here already.
        if self.options.first_message.is_none() {
            self.set_state(SessionState::Idle);
        }
        self.go_on();
    }

    fn turn_ended(&mut self, reason: &str) {
        match reason {
            "refusal" => self.report("the agent refused to go on"),
            "max_tokens" | "max_turn_requests" => self.report("the agent reached a limit of this turn"),
            _ => {}
        }
        for event in self.updates.unfinished() {
            self.session.emit(event);
        }
        for question in std::mem::take(&mut self.questions) {
            self.send(&question.response(Answer::Unavailable));
        }
        self.cancel_sent = false;
        if self.now.is_empty() && self.later.is_empty() {
            self.set_state(SessionState::Idle);
        }
        self.go_on();
    }
}

fn path_text(folder: &Path) -> String {
    folder.to_string_lossy().into_owned()
}
