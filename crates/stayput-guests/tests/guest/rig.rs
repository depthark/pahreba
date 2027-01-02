//! The fake session, temporary folders and the probe that runs inside a sandbox.

use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use stayput_contracts::{
    Answer, Body, Exit, Session, SessionEvent, SessionInfo, SessionKind, SessionState, UiEvent,
    session::{Input, Question, When},
};
use stayput_guests::{AgentEntry, Guest, GuestOptions, Timings};

pub const LIMIT: Duration = Duration::from_secs(20);

pub struct Temp(pub PathBuf);

impl Temp {
    pub fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let name = format!("vg-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::SeqCst));
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Default)]
struct State {
    events: Vec<SessionEvent>,
    inputs: VecDeque<Input>,
    questions: Vec<Question>,
    answers: VecDeque<Answer>,
}

pub struct Fake {
    state: Mutex<State>,
    changed: Condvar,
    stopping: AtomicBool,
    pub info: Mutex<SessionInfo>,
}

impl Fake {
    pub fn new() -> Arc<Self> {
        let info = SessionInfo {
            id: "s1".into(),
            name: "test".into(),
            kind: SessionKind::Terminal,
            state: SessionState::Idle,
            folder: String::new(),
            branch: None,
            model: None,
            title: None,
            task: None,
            resume: None,
            started_ms: 0,
            changed_ms: 0,
            exit: None,
        };
        Arc::new(Self {
            state: Mutex::default(),
            changed: Condvar::new(),
            stopping: AtomicBool::new(false),
            info: Mutex::new(info),
        })
    }

    fn change(&self, change: impl FnOnce(&mut State)) {
        change(&mut self.state.lock().unwrap());
        self.changed.notify_all();
    }

    pub fn say(&self, text: &str) {
        self.input(text, When::Now);
    }

    pub fn input(&self, text: &str, when: When) {
        self.change(|state| state.inputs.push_back(Input::Say { text: text.to_owned(), when, tag: None }));
    }

    pub fn answer(&self, answer: Answer) {
        self.change(|state| state.answers.push_back(answer));
    }

    pub fn stop(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        self.changed.notify_all();
    }

    pub fn events(&self) -> Vec<SessionEvent> {
        self.state.lock().unwrap().events.clone()
    }

    pub fn questions(&self) -> Vec<Question> {
        self.state.lock().unwrap().questions.clone()
    }

    /// All text of the agent.
    pub fn text(&self) -> String {
        self.events()
            .iter()
            .filter_map(|event| match event {
                SessionEvent::GuestText { text, thought: false } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    /// What Stayput itself said.
    pub fn reports(&self) -> String {
        self.events()
            .iter()
            .filter_map(|event| match event {
                SessionEvent::Task { event: UiEvent::Error { message, .. } } => Some(format!("{message}\n")),
                _ => None,
            })
            .collect()
    }

    fn wait(&self, what: &str, done: impl Fn(&State) -> bool) {
        let deadline = Instant::now() + LIMIT;
        let mut state = self.state.lock().unwrap();
        while !done(&state) {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "waited in vain for {what}: {:#?}", state.events);
            state = self.changed.wait_timeout(state, left).unwrap().0;
        }
    }

    pub fn wait_text(&self, part: &str) {
        self.wait(part, |state| {
            let all: String = state
                .events
                .iter()
                .filter_map(|event| match event {
                    SessionEvent::GuestText { text, .. } => Some(text.as_str()),
                    _ => None,
                })
                .collect();
            all.contains(part)
        });
    }

    /// Waits until the agent is idle for the `n`th time.
    pub fn wait_idle(&self, n: usize) {
        let idle = |event: &&SessionEvent| matches!(event, SessionEvent::State { state: SessionState::Idle });
        self.wait("idle", |state| state.events.iter().filter(idle).count() >= n);
    }

    pub fn wait_said(&self, said: &str) {
        self.wait(said, |state| {
            state.events.iter().any(|event| matches!(event, SessionEvent::Said { text, .. } if text == said))
        });
    }

    pub fn wait_question(&self, n: usize) {
        self.wait("a question", |state| state.questions.len() >= n);
    }
}

impl Session for Fake {
    fn emit(&self, event: SessionEvent) {
        self.change(|state| state.events.push(event));
    }

    fn ask(&self, question: Question) -> Answer {
        self.change(|state| state.questions.push(question));
        let mut state = self.state.lock().unwrap();
        while !self.stopping() {
            if let Some(answer) = state.answers.pop_front() {
                return answer;
            }
            state = self.changed.wait_timeout(state, Duration::from_millis(20)).unwrap().0;
        }
        Answer::Unavailable
    }

    fn next(&self, wait: Duration) -> Option<Input> {
        let mut state = self.state.lock().unwrap();
        if state.inputs.is_empty() && !self.stopping() {
            state = self.changed.wait_timeout(state, wait).unwrap().0;
        }
        state.inputs.pop_front()
    }

    fn stopping(&self) -> bool {
        self.stopping.load(Ordering::SeqCst)
    }

    fn update(&self, change: &mut dyn FnMut(&mut SessionInfo)) {
        change(&mut self.info.lock().unwrap());
    }
}

/// The fake agent is this test program.
pub fn entry(flags: &[&str]) -> AgentEntry {
    let program = std::env::current_exe().unwrap().to_string_lossy().into_owned();
    let mut args = vec!["--fake-agent".to_owned()];
    args.extend(flags.iter().map(|&flag| flag.to_owned()));
    AgentEntry { name: "fake".into(), program, args, ..AgentEntry::default() }
}

pub fn options(agent: AgentEntry, folder: &Path) -> GuestOptions {
    let env = vec![("PATH".to_owned(), "/usr/bin:/bin".to_owned())];
    let mut options = GuestOptions::new(agent, folder.to_owned(), env);
    options.sandbox = false;
    options.timings = Timings { start: LIMIT, cancel: Duration::from_millis(300), exit: Duration::from_millis(300) };
    options
}

pub struct Running {
    pub session: Arc<Fake>,
    body: Option<thread::JoinHandle<Exit>>,
    _folder: Temp,
}

impl Running {
    pub fn start(flags: &[&str], change: impl FnOnce(&mut GuestOptions)) -> Self {
        let folder = Temp::new();
        let mut options = options(entry(flags), &folder.0);
        change(&mut options);
        let guest = Box::new(Guest::new(options).unwrap());
        let session = Fake::new();
        let shared: Arc<dyn Session> = session.clone();
        Self { session, body: Some(thread::spawn(move || guest.run(shared))), _folder: folder }
    }

    pub fn new() -> Self {
        Self::start(&[], |_| {})
    }

    /// Waits for the body to return by itself.
    pub fn exit(mut self) -> (Exit, Arc<Fake>) {
        let body = self.body.take().unwrap();
        let deadline = Instant::now() + LIMIT;
        while !body.is_finished() {
            assert!(Instant::now() < deadline, "the body did not return: {:#?}", self.session.events());
            thread::sleep(Duration::from_millis(5));
        }
        (body.join().unwrap(), self.session.clone())
    }

    pub fn stop(self) -> (Exit, Arc<Fake>) {
        self.session.stop();
        self.exit()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // Also after a failed assertion: the agent must not stay behind.
        if let Some(body) = self.body.take() {
            self.session.stop();
            let _ = body.join();
        }
    }
}

/// What an agent can reach. Runs inside the fake agent; the paths come from its environment.
#[cfg(unix)]
pub fn probe() -> String {
    use std::{
        io::{Read, Write},
        net::TcpStream,
        os::unix::net::UnixStream,
    };
    let var = |name: &str| std::env::var(name).unwrap_or_default();
    let mut all = String::new();
    let mut report = |name: &str, ok: bool| all.push_str(&format!("{name}={} ", if ok { "yes" } else { "no" }));
    let work = std::env::current_dir().unwrap_or_default().join("made");
    report("work", std::fs::write(&work, "x").is_ok() && std::fs::read(&work).is_ok());
    let settings = PathBuf::from(var("PROBE_SETTINGS"));
    report("login", std::fs::read_to_string(settings.join("auth.json")).is_ok());
    report("save", std::fs::write(settings.join("history"), "x").is_ok());
    report("secret", std::fs::read(var("PROBE_SECRET")).is_ok());
    let cat = std::process::Command::new("/bin/cat").arg(var("PROBE_SECRET")).output();
    report("secret-by-tool", cat.is_ok_and(|out| out.status.success()));
    report("socket", UnixStream::connect(var("PROBE_SOCKET")).is_ok());
    let port = |name: &str| var(name).parse::<u16>().unwrap_or(1);
    report("direct", TcpStream::connect(("127.0.0.1", port("PROBE_DIRECT"))).is_ok());
    let tunnel = |host: &str| {
        let proxy = var("HTTPS_PROXY");
        let mut stream = TcpStream::connect(proxy.strip_prefix("http://")?).ok()?;
        stream.set_read_timeout(Some(LIMIT)).ok()?;
        write!(stream, "CONNECT {host}:443 HTTP/1.1\r\n\r\n").ok()?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer).ok()?;
        Some(answer)
    };
    report("provider", tunnel("provider.test").is_some_and(|answer| answer.contains("model says hi")));
    report("other-host", tunnel("evil.test").is_some_and(|answer| answer.contains("200")));
    let nested = std::process::Command::new("/usr/bin/sandbox-exec")
        .args(["-p", "(version 1)(allow default)", "/usr/bin/true"])
        .output();
    report("own-sandbox", nested.is_ok_and(|out| out.status.success()));
    all
}

/// Opens one tunnel through the proxy of the sandbox and returns everything that came back.
#[cfg(unix)]
fn tunnel(authority: &str) -> Option<String> {
    use std::{
        io::{Read, Write},
        net::TcpStream,
    };
    let proxy = std::env::var("HTTPS_PROXY").ok()?;
    let mut stream = TcpStream::connect(proxy.strip_prefix("http://")?).ok()?;
    stream.set_read_timeout(Some(LIMIT)).ok()?;
    write!(stream, "CONNECT {authority} HTTP/1.1\r\n\r\n").ok()?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer).ok()?;
    Some(answer)
}

/// `try read:PATH write:PATH unix:PATH tcp:ADDRESS connect:HOST:PORT env:NAME ...`: one `yes`,
/// `no` or value for each, in order. Runs inside the fake agent.
#[cfg(unix)]
pub fn attempts(line: &str) -> String {
    use std::{net::TcpStream, os::unix::net::UnixStream};
    let word = |ok: bool| if ok { "yes".to_owned() } else { "no".to_owned() };
    let one = |action: &str| {
        let (kind, what) = action.split_once(':').unwrap_or((action, ""));
        match kind {
            "read" => word(std::fs::read(what).is_ok()),
            "write" => word(std::fs::write(what, "x").is_ok()),
            "unix" => word(UnixStream::connect(what).is_ok()),
            "tcp" => word(TcpStream::connect(what).is_ok()),
            "connect" => word(tunnel(what).is_some_and(|answer| answer.starts_with("HTTP/1.1 200"))),
            _ => std::env::var(what).unwrap_or_else(|_| "unset".to_owned()),
        }
    };
    line.split(' ').skip(1).map(one).collect::<Vec<_>>().join(" ")
}

#[cfg(unix)]
pub fn storm() -> String {
    let good =
        (0..500).filter(|_| tunnel("provider.test:443").is_some_and(|answer| answer.contains("model says hi"))).count();
    format!("{good} tunnels")
}
