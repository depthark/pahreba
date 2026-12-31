//! A session made for tests, and a terminal running in it.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, dead_code)]

use std::{
    collections::VecDeque,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use pahreba_contracts::{
    Answer, Body, Exit, Session, SessionEvent, SessionInfo, SessionKind, SessionState,
    session::{Input, Question},
};
use pahreba_terminal::{Terminal, TerminalHandle, TerminalOptions, TextRange};

pub const LIMIT: Duration = Duration::from_secs(20);

#[derive(Default)]
pub struct Seen {
    pub output: Vec<u8>,
    pub bytes: usize,
    pub pieces: usize,
    pub largest: usize,
    pub states: Vec<SessionState>,
    pub titles: Vec<String>,
    /// Keep the output itself, not only its size.
    pub discard: bool,
}

pub struct Fake {
    /// The lock a real host holds in `emit`, and while it calls `screen`.
    pub seen: Mutex<Seen>,
    changed: Condvar,
    input: Mutex<VecDeque<Input>>,
    typed: Condvar,
    stopping: AtomicBool,
    pub info: Mutex<SessionInfo>,
    pub asked: AtomicUsize,
    /// Makes `emit` hang, like a host that is stuck.
    pub stuck: AtomicBool,
}

impl Fake {
    pub fn new() -> Arc<Self> {
        let info = SessionInfo {
            id: "s7".into(),
            name: "t".into(),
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
            seen: Mutex::default(),
            changed: Condvar::new(),
            input: Mutex::default(),
            typed: Condvar::new(),
            stopping: AtomicBool::new(false),
            info: Mutex::new(info),
            asked: AtomicUsize::new(0),
            stuck: AtomicBool::new(false),
        })
    }

    pub fn send(&self, input: Input) {
        self.input.lock().unwrap().push_back(input);
        self.typed.notify_all();
    }

    pub fn stop(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        self.typed.notify_all();
    }

    /// Waits until the output satisfies `done`; fails after `LIMIT` with what had arrived.
    pub fn wait(&self, what: &str, done: impl Fn(&Seen) -> bool) {
        let seen = self.seen.lock().unwrap();
        let (seen, timeout) = self.changed.wait_timeout_while(seen, LIMIT, |seen| !done(seen)).unwrap();
        assert!(!timeout.timed_out(), "no {what} in {:?}", String::from_utf8_lossy(&seen.output));
    }

    pub fn wait_for(&self, text: &str) {
        self.wait(text, |seen| String::from_utf8_lossy(&seen.output).contains(text));
    }

    pub fn output(&self) -> String {
        String::from_utf8_lossy(&self.seen.lock().unwrap().output).into_owned()
    }
}

impl Session for Fake {
    fn emit(&self, event: SessionEvent) {
        while self.stuck.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
        let mut seen = self.seen.lock().unwrap();
        match event {
            SessionEvent::Output { data } => {
                let bytes = STANDARD.decode(data).unwrap();
                seen.pieces += 1;
                seen.bytes += bytes.len();
                seen.largest = seen.largest.max(bytes.len());
                if !seen.discard {
                    seen.output.extend(bytes);
                }
            }
            SessionEvent::State { state } => seen.states.push(state),
            SessionEvent::Title { title } => seen.titles.push(title),
            other => panic!("a terminal does not say {other:?}"),
        }
        drop(seen);
        self.changed.notify_all();
    }

    fn ask(&self, _: Question) -> Answer {
        self.asked.fetch_add(1, Ordering::SeqCst);
        Answer::Unavailable
    }

    fn next(&self, wait: Duration) -> Option<Input> {
        let input = self.input.lock().unwrap();
        let (mut input, _) = self.typed.wait_timeout_while(input, wait, |q| q.is_empty() && !self.stopping()).unwrap();
        input.pop_front()
    }

    fn stopping(&self) -> bool {
        self.stopping.load(Ordering::SeqCst)
    }

    fn update(&self, change: &mut dyn FnMut(&mut SessionInfo)) {
        // As a host would: under its lock.
        let _seen = self.seen.lock().unwrap();
        change(&mut self.info.lock().unwrap());
    }
}

pub struct Running {
    pub session: Arc<Fake>,
    pub handle: TerminalHandle,
    thread: Option<JoinHandle<Exit>>,
    pub home: tempfile::TempDir,
}

/// Options that run `script` in `/bin/sh` with a home of its own.
pub fn shell(script: &str) -> TerminalOptions {
    TerminalOptions {
        program: Some("/bin/sh".into()),
        args: vec!["-c".into(), script.into()],
        ..TerminalOptions::default()
    }
}

pub fn start(options: TerminalOptions) -> Running {
    start_in(Fake::new(), options)
}

pub fn start_in(session: Arc<Fake>, mut options: TerminalOptions) -> Running {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().to_str().unwrap().to_owned();
    options.env.push(("HOME".into(), path));
    options.cwd.get_or_insert_with(|| home.path().to_owned());
    let terminal = Terminal::new(options);
    let handle = terminal.handle();
    let inside = Arc::clone(&session);
    let thread = std::thread::spawn(move || Box::new(terminal).run(inside));
    Running { session, handle, thread: Some(thread), home }
}

impl Running {
    pub fn type_text(&self, text: &str) {
        self.session.send(Input::Type(text.as_bytes().to_vec()));
    }

    /// Waits for the program to end.
    pub fn finish(&mut self) -> Exit {
        let thread = self.thread.take().expect("already finished");
        let until = Instant::now() + Duration::from_secs(120);
        while !thread.is_finished() {
            assert!(Instant::now() < until, "did not end: {:?}", self.session.output());
            std::thread::sleep(Duration::from_millis(5));
        }
        thread.join().unwrap()
    }

    pub fn text(&self) -> String {
        self.handle.text(TextRange::All)
    }

    pub fn screen_bytes(&self) -> Vec<u8> {
        match self.handle.screen() {
            SessionEvent::Screen { data, .. } => STANDARD.decode(data).unwrap(),
            other => panic!("not a screen: {other:?}"),
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.session.stuck.store(false, Ordering::SeqCst);
        self.session.stop();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Is this process still there? A zombie is not.
pub fn lives(pid: u32) -> bool {
    let out = std::process::Command::new("ps").args(["-o", "stat=", "-p", &pid.to_string()]).output().unwrap();
    let state = String::from_utf8_lossy(&out.stdout);
    !state.trim().is_empty() && !state.trim().starts_with('Z')
}

/// The number printed after `label=`.
pub fn number_after(output: &str, label: &str) -> u32 {
    let start = output.find(&format!("{label}=")).expect(label) + label.len() + 1;
    output[start..].chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap()
}

/// Resident memory of this test program in KB.
pub fn resident_kb() -> usize {
    let pid = std::process::id().to_string();
    let out = std::process::Command::new("ps").args(["-o", "rss=", "-p", &pid]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).trim().parse().unwrap()
}
