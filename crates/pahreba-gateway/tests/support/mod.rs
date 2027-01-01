//! Real sessions (this test binary is also their process), a running gateway and a client.

use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use pahreba_contracts::{
    Answer, Body, Exit, Session, SessionEvent, SessionInfo, SessionKind, SessionState,
    gateway::{FromGateway, GATEWAY, GatewayError, Query, Reply, Right, Start, ToGateway},
    session::{FromSession, GuestStep, Input, Question, ToSession, When},
};
use pahreba_gateway::{Devices, Gateway, Launcher, Options};
use tungstenite::{Message, WebSocket, client::IntoClientRequest};

pub const LIMIT: Duration = Duration::from_secs(20);

// ---------------------------------------------------------------- the other processes

struct TestBody;

fn tool(session: &Arc<dyn Session>, title: String, output: Option<String>) {
    session.emit(SessionEvent::GuestTool { id: "t".into(), title, step: GuestStep::Done, output });
}

impl Body for TestBody {
    fn run(self: Box<Self>, session: Arc<dyn Session>) -> Exit {
        session.update(&mut |info| info.title = Some(std::process::id().to_string()));
        session.emit(SessionEvent::State { state: SessionState::Idle });
        let born = Instant::now();
        let ticking = std::env::var_os("PAHREBA_TEST_TICK").is_some();
        let mut ticks = 0_u64;
        // A session that a broken test forgot ends by itself.
        while born.elapsed() < Duration::from_secs(120) {
            if session.stopping() {
                return Exit::Interrupted;
            }
            let text = match session.next(Duration::from_millis(if ticking { 10 } else { 500 })) {
                Some(Input::Say { text, .. }) => text,
                Some(Input::Type(keys)) => format!("typed {}", String::from_utf8_lossy(&keys)),
                Some(Input::Resize { cols, rows }) => format!("resize {cols} {rows}"),
                None => {
                    if ticking {
                        ticks += 1;
                        tool(&session, format!("tick {ticks}"), None);
                    }
                    continue;
                }
            };
            let (word, rest) = text.split_once(' ').unwrap_or((&text, ""));
            let count: usize = rest.parse().unwrap_or(0);
            match word {
                "quit" => return Exit::Done,
                "ask" => {
                    let question = Question::Guest { title: "may I".into(), detail: "d".into() };
                    let answer = session.ask(question);
                    tool(&session, format!("answer {answer:?}"), None);
                }
                "paced" | "flood" => {
                    for n in 0..count {
                        tool(&session, format!("n {n}"), (word == "flood").then(|| "x".repeat(4096)));
                        if word == "paced" && n % 20 == 0 {
                            thread::sleep(Duration::from_millis(1));
                        }
                    }
                    tool(&session, "end".into(), None);
                }
                _ => tool(&session, text.clone(), None),
            }
        }
        Exit::Error
    }
}

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_default()
}

/// What this binary does when a test starts it. Called by the test named `role`.
pub fn role() {
    match env("PAHREBA_TEST_ROLE").as_str() {
        "session" => {
            let options = pahreba_host::Options {
                sessions: env("PAHREBA_TEST_FOLDER").into(),
                id: env("PAHREBA_TEST_ID"),
                name: env("PAHREBA_TEST_ID"),
                kind: SessionKind::Task,
                folder: env("PAHREBA_TEST_WORK"),
                branch: None,
                model: None,
                task: None,
                resume: None,
            };
            if env("PAHREBA_TEST_AGAIN").is_empty() {
                pahreba_host::serve(options, Box::new(TestBody));
            } else {
                pahreba_host::serve_again(options, Box::new(TestBody));
            }
        }
        "gateway" => {
            let mut options = Options::new(env("PAHREBA_TEST_GATEWAY").into(), env("PAHREBA_TEST_FOLDER").into());
            options.address = env("PAHREBA_TEST_ADDRESS").parse().unwrap();
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            runtime.block_on(pahreba_gateway::serve(options, Arc::new(NoLauncher))).unwrap();
        }
        _ => {}
    }
}

fn me(role: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(["--exact", "role", "--nocapture"]).env("PAHREBA_TEST_ROLE", role);
    command
}

struct NoLauncher;

impl Launcher for NoLauncher {
    fn start(&self, _: Start, _: &Path, _: Option<&str>, _: bool) -> Result<String, String> {
        Err("this gateway starts nothing".into())
    }
}

// ---------------------------------------------------------------- the world of one test

#[derive(Clone)]
pub struct World {
    temp: Arc<tempfile::TempDir>,
    pub sessions: PathBuf,
    pub gateway: PathBuf,
    /// Pids of everything started, so that nothing stays behind.
    started: Arc<Mutex<Vec<String>>>,
}

impl World {
    pub fn new() -> Self {
        let temp = Arc::new(tempfile::tempdir().unwrap());
        let root = temp.path().canonicalize().unwrap();
        Self { sessions: root.join("sessions"), gateway: root.join("gateway"), temp, started: Arc::default() }
    }

    pub fn root(&self) -> PathBuf {
        self.temp.path().canonicalize().unwrap()
    }

    /// A folder to work in.
    pub fn folder(&self, name: &str) -> PathBuf {
        let folder = self.root().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    pub fn session(&self, id: &str, work: &Path) -> SessionInfo {
        self.session_with(id, work, false)
    }

    pub fn session_with(&self, id: &str, work: &Path, ticking: bool) -> SessionInfo {
        let mut command = me("session");
        command
            .env("HOME", self.root())
            .env("PAHREBA_TEST_FOLDER", &self.sessions)
            .env("PAHREBA_TEST_ID", id)
            .env("PAHREBA_TEST_WORK", work);
        if ticking {
            command.env("PAHREBA_TEST_TICK", "1");
        }
        pahreba_host::start(&self.sessions, id, command, LIMIT).unwrap();
        self.started.lock().unwrap().push(id.to_owned());
        wait_for("the body", || self.info(id).filter(|i| i.title.is_some() && i.state != SessionState::Working))
    }

    /// Starts an ended session again under its id.
    pub fn resume(&self, id: &str, work: &Path) {
        // The process that ended holds the session until its last lines are out.
        wait_for("the old process to go", || {
            let mut command = me("session");
            command
                .env("HOME", self.root())
                .env("PAHREBA_TEST_FOLDER", &self.sessions)
                .env("PAHREBA_TEST_ID", id)
                .env("PAHREBA_TEST_WORK", work)
                .env("PAHREBA_TEST_AGAIN", "1");
            match pahreba_host::start_again(&self.sessions, id, command, LIMIT) {
                Err(pahreba_host::Error::StillRunning) => None,
                started => Some(started.unwrap()),
            }
        });
        wait_for("the body", || self.info(id).filter(|i| i.state == SessionState::Idle));
    }

    pub fn info(&self, id: &str) -> Option<SessionInfo> {
        pahreba_host::list(&self.sessions).unwrap().into_iter().find(|s| s.id == id)
    }

    pub fn saved(&self, id: &str) -> String {
        std::fs::read_to_string(self.sessions.join(id).join("events.jsonl")).unwrap_or_default()
    }

    /// The gateway in this process.
    pub fn serve(&self) -> Running {
        self.serve_with(|_| {})
    }

    pub fn serve_with(&self, change: impl FnOnce(&mut Options)) -> Running {
        let mut options = Options::new(self.gateway.clone(), self.sessions.clone());
        options.computer = "test computer".into();
        change(&mut options);
        let launcher = Arc::new(FakeLauncher(self.clone()));
        let (address_in, address) = std::sync::mpsc::channel();
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let thread = thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            runtime.block_on(async {
                let gateway = Gateway::bind(options, launcher).await.unwrap();
                address_in.send(gateway.address()).unwrap();
                gateway.run(async move { drop(stopped.await) }).await.unwrap();
            });
        });
        Running { address: address.recv_timeout(LIMIT).unwrap(), stop: Some(stop), thread: Some(thread) }
    }

    /// The gateway as a process of its own, to be killed or measured.
    pub fn serve_apart(&self, address: SocketAddr) -> (Process, SocketAddr) {
        let file = self.gateway.join("window.json");
        drop(std::fs::remove_file(&file));
        let child = me("gateway")
            .env("HOME", self.root())
            .env("PAHREBA_TEST_FOLDER", &self.sessions)
            .env("PAHREBA_TEST_GATEWAY", &self.gateway)
            .env("PAHREBA_TEST_ADDRESS", address.to_string())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let process = Process(child);
        let address = wait_for("the gateway", || {
            let address: SocketAddr = self.window()?.0.parse().ok()?;
            TcpStream::connect(address).ok().map(|_| address)
        });
        (process, address)
    }

    /// Address and token the window on this computer reads.
    pub fn window(&self) -> Option<(String, String)> {
        let text = std::fs::read(self.gateway.join("window.json")).ok()?;
        let json: serde_json::Value = serde_json::from_slice(&text).ok()?;
        Some((json["address"].as_str()?.to_owned(), json["token"].as_str()?.to_owned()))
    }

    pub fn window_token(&self) -> String {
        self.window().unwrap().1
    }

    /// Pairs a device as `pahreba` would, and returns its id and token.
    pub fn device(&self, right: Right) -> (String, String) {
        let devices = Devices::open(&self.gateway).unwrap();
        let paired = devices.redeem(&devices.pair("phone", right).unwrap()).unwrap();
        (paired.id, paired.token)
    }
}

impl Drop for World {
    fn drop(&mut self) {
        // The last one of the clones that the test holds; the launcher's clone goes with the gateway.
        if Arc::strong_count(&self.temp) > 1 {
            return;
        }
        for info in pahreba_host::list(&self.sessions).unwrap_or_default() {
            if info.state.is_live()
                && let Some(pid) = info.title.and_then(|t| t.parse::<i32>().ok())
            {
                // SAFETY: plain call with the process id of a child of this test.
                unsafe { libc::kill(pid, libc::SIGKILL) };
                // SAFETY: signal 0 only asks.
                wait_for("the end of a session", || (unsafe { libc::kill(pid, 0) } != 0).then_some(()));
            }
            // A killed session cannot take its socket out of /tmp itself.
            if let Ok(socket) = std::fs::read_to_string(self.sessions.join(&info.id).join("socket"))
                && socket.starts_with("/tmp/")
            {
                drop(std::fs::remove_file(socket));
            }
        }
    }
}

struct FakeLauncher(World);

impl Launcher for FakeLauncher {
    fn start(&self, what: Start, folder: &Path, name: Option<&str>, worktree: bool) -> Result<String, String> {
        match what {
            Start::Task { text, .. } if text == "fail" => Err("no\u{1b} model".into()),
            _ => {
                assert!(!worktree);
                let id = name.unwrap_or("started").to_owned();
                self.0.session(&id, folder);
                Ok(id)
            }
        }
    }
}

pub struct Running {
    pub address: SocketAddr,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.stop.take().unwrap().send(());
        self.thread.take().unwrap().join().unwrap();
    }
}

/// A child process that is killed at the end.
pub struct Process(pub Child);

impl Drop for Process {
    fn drop(&mut self) {
        drop(self.0.kill());
        drop(self.0.wait());
    }
}

pub fn wait_for<T>(what: &str, mut ready: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + LIMIT;
    loop {
        if let Some(value) = ready() {
            return value;
        }
        assert!(Instant::now() < deadline, "waited too long for {what}");
        thread::sleep(Duration::from_millis(10));
    }
}

// ---------------------------------------------------------------- HTTP

/// Sends a request as written and returns the whole answer.
pub fn http(address: SocketAddr, request: &str) -> String {
    let mut stream = TcpStream::connect(address).unwrap();
    stream.set_read_timeout(Some(LIMIT)).unwrap();
    stream.write_all(request.as_bytes()).unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).unwrap();
    String::from_utf8_lossy(&answer).into_owned()
}

pub fn get(address: SocketAddr, path: &str) -> String {
    http(address, &format!("GET {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"))
}

pub fn status(answer: &str) -> u16 {
    answer.split(' ').nth(1).and_then(|s| s.parse().ok()).unwrap_or(0)
}

pub fn post_pair(address: SocketAddr, extra: &str, body: &str) -> String {
    let request = format!(
        "POST /pair HTTP/1.1\r\nHost: {address}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    http(address, &request)
}

// ---------------------------------------------------------------- the client

/// The socket upgrade with these headers; the status code when it is refused.
pub fn upgrade(address: SocketAddr, host: &str, origin: Option<&str>) -> Result<WebSocket<TcpStream>, u16> {
    let mut request = format!("ws://{address}/v1").into_client_request().unwrap();
    request.headers_mut().insert("host", host.parse().unwrap());
    if let Some(origin) = origin {
        request.headers_mut().insert("origin", origin.parse().unwrap());
    }
    let stream = TcpStream::connect(address).unwrap();
    stream.set_read_timeout(Some(LIMIT)).unwrap();
    match tungstenite::client(request, stream) {
        Ok((socket, _)) => Ok(socket),
        Err(tungstenite::HandshakeError::Failure(tungstenite::Error::Http(answer))) => Err(answer.status().as_u16()),
        Err(other) => panic!("no upgrade: {other}"),
    }
}

pub struct Client {
    pub socket: WebSocket<TcpStream>,
    requests: u64,
}

impl Client {
    pub fn open(address: SocketAddr) -> Self {
        let socket = upgrade(address, &address.to_string(), Some(&format!("http://{address}"))).unwrap();
        Self { socket, requests: 0 }
    }

    /// Connected and welcomed.
    pub fn enter(address: SocketAddr, token: &str) -> Self {
        let mut client = Self::open(address);
        client.send(&ToGateway::Enter { v: GATEWAY, token: token.into() });
        assert!(matches!(client.next(), Some(FromGateway::Welcome { v: GATEWAY, .. })));
        client
    }

    pub fn send(&mut self, message: &ToGateway) {
        self.socket.send(Message::text(serde_json::to_string(message).unwrap())).unwrap();
    }

    /// `None` when the gateway closed the connection.
    pub fn next(&mut self) -> Option<FromGateway> {
        loop {
            match self.socket.read() {
                Ok(Message::Text(text)) => return Some(serde_json::from_str(&text).unwrap()),
                Ok(Message::Close(_)) => return None,
                Ok(_) => {}
                Err(tungstenite::Error::Io(error))
                    if matches!(error.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) =>
                {
                    panic!("nothing came in time")
                }
                Err(_) => return None,
            }
        }
    }

    pub fn until<T>(&mut self, mut wanted: impl FnMut(FromGateway) -> Option<T>) -> T {
        let deadline = Instant::now() + LIMIT;
        loop {
            assert!(Instant::now() < deadline, "not found in time");
            if let Some(value) = wanted(self.next().expect("the connection ended")) {
                return value;
            }
        }
    }

    pub fn closed(&mut self) -> GatewayError {
        loop {
            match self.next() {
                Some(FromGateway::Closed { why }) => {
                    assert!(self.next().is_none());
                    return why;
                }
                Some(_) => {}
                None => panic!("the end without a reason"),
            }
        }
    }

    pub fn attach(&mut self, session: &str, after: Option<u64>) {
        self.send(&ToGateway::Attach { session: session.into(), after });
    }

    pub fn to(&mut self, session: &str, message: ToSession) {
        self.send(&ToGateway::Send { session: session.into(), message });
    }

    pub fn say(&mut self, session: &str, text: &str) {
        self.to(session, ToSession::Say { text: text.into(), when: When::Now, tag: None });
    }

    pub fn answer(&mut self, session: &str, ask: u64, answer: Answer) {
        self.to(session, ToSession::Answer { ask, answer });
    }

    /// The next event of a session: number and event.
    pub fn event(&mut self, session: &str) -> (Option<u64>, SessionEvent) {
        self.until(|message| match message {
            FromGateway::From { session: from, message: FromSession::Event { seq, event, .. } } if from == session => {
                Some((seq, *event))
            }
            _ => None,
        })
    }

    pub fn tool(&mut self, session: &str, start: &str) -> String {
        loop {
            if let (_, SessionEvent::GuestTool { title, .. }) = self.event(session)
                && title.starts_with(start)
            {
                return title;
            }
        }
    }

    pub fn question(&mut self, session: &str) -> u64 {
        loop {
            if let (_, SessionEvent::Ask { ask, .. }) = self.event(session) {
                return ask;
            }
        }
    }

    pub fn refused(&mut self, session: &str) -> pahreba_contracts::session::Refusal {
        self.until(|message| match message {
            FromGateway::From { session: from, message: FromSession::Refused { why } } if from == session => Some(why),
            _ => None,
        })
    }

    pub fn reply(&mut self, request: u64) -> Reply {
        self.until(|message| match message {
            FromGateway::Reply { request: r, reply } if r == request => Some(reply),
            _ => None,
        })
    }

    pub fn ask(&mut self, query: Query) -> Reply {
        self.requests += 1;
        let request = self.requests;
        self.send(&ToGateway::Ask { request, query });
        self.reply(request)
    }

    pub fn start(&mut self, text: &str, folder: &Path, name: &str) -> Reply {
        self.requests += 1;
        let request = self.requests;
        let what = Start::Task { text: text.into(), model: None };
        let folder = folder.to_str().unwrap().to_owned();
        self.send(&ToGateway::Start { request, what, folder, name: Some(name.into()), worktree: false });
        self.reply(request)
    }
}

pub fn failed(reply: Reply) -> GatewayError {
    match reply {
        Reply::Failed { code, .. } => code,
        other => panic!("not refused: {other:?}"),
    }
}
