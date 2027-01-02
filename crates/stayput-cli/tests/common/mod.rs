//! The real `stayput` program in a real pseudo terminal, with invented files and a scripted model.
#![allow(dead_code, reason = "each test program uses a part")]
#![allow(unsafe_code, reason = "a pseudo terminal needs libc")]
#![allow(clippy::unwrap_used, clippy::panic, reason = "a failed step must fail the test")]

use std::{
    fs::File,
    io::{Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::process::CommandExt,
    },
    path::Path,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use serde_json::json;
use stayput_evals::fake_server::{FakeServer, Turn};

pub const PATIENCE: Duration = Duration::from_secs(20);
pub const PROMPT: &str = "Type yes, no, or more.";
pub const OUTSIDE: &str = "OUTSIDE-6c1d-invented";

pub struct Terminal {
    pub master: File,
    pub child: Child,
    seen: Arc<Mutex<Vec<u8>>>,
    reader: Option<JoinHandle<()>>,
}

pub fn pseudo_terminal() -> (File, File) {
    let (mut master, mut slave) = (0, 0);
    // SAFETY: two valid places for the descriptors; no name, settings or size.
    let ok = unsafe {
        libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut())
    };
    assert_eq!(ok, 0, "openpty");
    for fd in [master, slave] {
        // SAFETY: a descriptor just opened; children of other tests must not inherit it.
        unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
    }
    // SAFETY: both descriptors are open and owned by nobody else.
    unsafe { (File::from_raw_fd(master), File::from_raw_fd(slave)) }
}

impl Terminal {
    pub fn start(folder: &Path, home: &Path, args: &[&str]) -> Self {
        Self::redirected(folder, home, args, None, None)
    }

    /// Like `start`, with standard output or standard error going elsewhere, as after `>` or `|`.
    pub fn redirected(folder: &Path, home: &Path, args: &[&str], out: Option<Stdio>, err: Option<Stdio>) -> Self {
        let mut command = stayput(folder, home);
        command.args(args);
        Self::of(command, pseudo_terminal(), out, err)
    }

    pub fn of(mut command: Command, pair: (File, File), out: Option<Stdio>, err: Option<Stdio>) -> Self {
        let (master, slave) = pair;
        command.stdin(Stdio::from(slave.try_clone().unwrap()));
        command.stdout(out.unwrap_or_else(|| Stdio::from(slave.try_clone().unwrap())));
        command.stderr(err.unwrap_or_else(|| Stdio::from(slave)));
        // SAFETY: only calls that are allowed between fork and exec. A new session with this
        // terminal as its own, so that Ctrl-C reaches the program.
        unsafe {
            command.pre_exec(|| {
                libc::setsid();
                libc::ioctl(0, libc::TIOCSCTTY as _, 0);
                Ok(())
            });
        }
        let child = command.spawn().unwrap();
        // The command still holds the other end of the terminal.
        drop(command);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (mut from, to) = (master.try_clone().unwrap(), Arc::clone(&seen));
        let reader = thread::spawn(move || {
            let mut bytes = [0; 4096];
            while let Ok(count @ 1..) = from.read(&mut bytes) {
                to.lock().unwrap().extend_from_slice(&bytes[..count]);
            }
        });
        Self { master, child, seen, reader: Some(reader) }
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.seen.lock().unwrap()).into_owned()
    }

    #[track_caller]
    pub fn wait_for(&self, wanted: &str, times: usize) {
        let start = Instant::now();
        while self.text().matches(wanted).count() < times {
            assert!(start.elapsed() < PATIENCE, "no {wanted:?} in {:?}", self.text());
            thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn keys(&mut self, keys: &str) {
        assert!(self.master.as_raw_fd() >= 0);
        self.master.write_all(keys.as_bytes()).unwrap();
    }

    pub fn running(&mut self) -> bool {
        self.child.try_wait().unwrap().is_none()
    }

    /// Waits for the end, checks that the output is clean and returns the exit code and it.
    #[track_caller]
    pub fn end(mut self) -> (Option<i32>, String) {
        let start = Instant::now();
        while self.running() {
            assert!(start.elapsed() < PATIENCE, "still running: {:?}", self.text());
            thread::sleep(Duration::from_millis(10));
        }
        let code = self.child.wait().unwrap().code();
        self.reader.take().unwrap().join().unwrap();
        let text = self.text();
        assert_clean(&text);
        (code, text)
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn stayput(folder: &Path, home: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_stayput"));
    // A colour terminal, so that anything that would colour its output does.
    command.current_dir(folder).env_clear().env("HOME", home).env("STAYPUT_LANG", "en").env("TERM", "xterm-256color");
    command
}

/// No escape sequences, no line that is rewritten, no drawn boxes.
#[track_caller]
pub fn assert_clean(text: &str) {
    assert!(!text.contains('\u{1b}'), "escape: {text:?}");
    // The terminal writes each newline as CR LF, and macOS sometimes doubles that CR when its buffer is
    // full. A CR before anything else would rewrite a line.
    let mut rest = text.split('\r').skip(1);
    assert!(rest.all(|after| after.is_empty() || after.starts_with('\n')), "carriage return: {text:?}");
    assert!(!text.chars().any(|ch| ('\u{2500}'..='\u{259f}').contains(&ch)), "box: {text:?}");
}

pub struct Setup {
    pub folder: tempfile::TempDir,
    pub home: tempfile::TempDir,
    pub outside: tempfile::TempDir,
}

/// Ends every session of a test, also of a failed one.
impl Drop for Setup {
    fn drop(&mut self) {
        let _ = stayput(self.folder.path(), self.home.path()).arg("stop").output();
    }
}

impl Setup {
    pub fn new() -> Self {
        let setup = Self {
            folder: tempfile::tempdir().unwrap(),
            home: tempfile::tempdir().unwrap(),
            outside: tempfile::tempdir().unwrap(),
        };
        std::fs::write(setup.outside.path().join("other.txt"), OUTSIDE).unwrap();
        setup
    }

    /// A task whose first step needs a person: reading a file outside the folder.
    pub fn asking(&self, extra: &[&str]) -> (Terminal, FakeServer) {
        let path = self.outside.path().join("other.txt");
        let read = Turn::Call { tool: "read", args: json!({ "path": path }) };
        let server = FakeServer::start(vec![read, Turn::Say("End \u{1b}[2J\rof it.".into())]);
        let port = server.port.to_string();
        let mut args = vec!["--port", port.as_str(), "read it"];
        args.extend(extra);
        (self.terminal(&args), server)
    }

    pub fn terminal(&self, args: &[&str]) -> Terminal {
        Terminal::start(self.folder.path(), self.home.path(), args)
    }
}

pub fn model_saw_the_file(server: &FakeServer) -> bool {
    format!("{:?}", server.requests.lock().unwrap()).contains(OUTSIDE)
}

pub struct Piped {
    pub code: Option<i32>,
    pub out: String,
    pub err: String,
}

/// Without a terminal, with `input` on standard input.
pub fn piped(setup: &Setup, args: &[&str], input: &str) -> Piped {
    let mut command = stayput(setup.folder.path(), setup.home.path());
    command.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().unwrap();
    // The program may end without reading.
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    let output = child.wait_with_output().unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    let piped = Piped { code: output.status.code(), out: text(output.stdout), err: text(output.stderr) };
    for text in [&piped.out, &piped.err] {
        assert_clean(text);
        assert!(!text.contains('\r'), "no terminal adds one here: {text:?}");
    }
    piped
}
