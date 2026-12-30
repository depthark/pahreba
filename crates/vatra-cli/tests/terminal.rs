//! The real `vatra` program in a real pseudo terminal: what a person sees and what their keys do.
#![cfg(unix)]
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
use vatra_evals::fake_server::{FakeServer, Turn};

const PATIENCE: Duration = Duration::from_secs(20);
const PROMPT: &str = "Type yes, no, or more.";
const OUTSIDE: &str = "OUTSIDE-6c1d-invented";

struct Terminal {
    master: File,
    child: Child,
    seen: Arc<Mutex<Vec<u8>>>,
    reader: Option<JoinHandle<()>>,
}

fn pseudo_terminal() -> (File, File) {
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
    fn start(folder: &Path, home: &Path, args: &[&str]) -> Self {
        Self::redirected(folder, home, args, None, None)
    }

    /// Like `start`, with standard output or standard error going elsewhere, as after `>` or `|`.
    fn redirected(folder: &Path, home: &Path, args: &[&str], out: Option<Stdio>, err: Option<Stdio>) -> Self {
        let (master, slave) = pseudo_terminal();
        let mut command = vatra(folder, home);
        command.args(args);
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

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.seen.lock().unwrap()).into_owned()
    }

    #[track_caller]
    fn wait_for(&self, wanted: &str, times: usize) {
        let start = Instant::now();
        while self.text().matches(wanted).count() < times {
            assert!(start.elapsed() < PATIENCE, "no {wanted:?} in {:?}", self.text());
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn keys(&mut self, keys: &str) {
        assert!(self.master.as_raw_fd() >= 0);
        self.master.write_all(keys.as_bytes()).unwrap();
    }

    fn running(&mut self) -> bool {
        self.child.try_wait().unwrap().is_none()
    }

    /// Waits for the end, checks that the output is clean and returns the exit code and it.
    #[track_caller]
    fn end(mut self) -> (Option<i32>, String) {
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

fn vatra(folder: &Path, home: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_vatra"));
    // A colour terminal, so that anything that would colour its output does.
    command.current_dir(folder).env_clear().env("HOME", home).env("VATRA_LANG", "en").env("TERM", "xterm-256color");
    command
}

/// No escape sequences, no line that is rewritten, no drawn boxes.
#[track_caller]
fn assert_clean(text: &str) {
    assert!(!text.contains('\u{1b}'), "escape: {text:?}");
    // The terminal writes each newline as CR LF, and macOS sometimes doubles that CR when its buffer is
    // full. A CR before anything else would rewrite a line.
    let mut rest = text.split('\r').skip(1);
    assert!(rest.all(|after| after.is_empty() || after.starts_with('\n')), "carriage return: {text:?}");
    assert!(!text.chars().any(|ch| ('\u{2500}'..='\u{259f}').contains(&ch)), "box: {text:?}");
}

struct Setup {
    folder: tempfile::TempDir,
    home: tempfile::TempDir,
    outside: tempfile::TempDir,
}

impl Setup {
    fn new() -> Self {
        let setup = Self {
            folder: tempfile::tempdir().unwrap(),
            home: tempfile::tempdir().unwrap(),
            outside: tempfile::tempdir().unwrap(),
        };
        std::fs::write(setup.outside.path().join("other.txt"), OUTSIDE).unwrap();
        setup
    }

    /// A task whose first step needs a person: reading a file outside the folder.
    fn asking(&self, extra: &[&str]) -> (Terminal, FakeServer) {
        let path = self.outside.path().join("other.txt");
        let read = Turn::Call { tool: "read", args: json!({ "path": path }) };
        let server = FakeServer::start(vec![read, Turn::Say("End \u{1b}[2J\rof it.".into())]);
        let port = server.port.to_string();
        let mut args = vec!["--port", port.as_str(), "read it"];
        args.extend(extra);
        (self.terminal(&args), server)
    }

    fn terminal(&self, args: &[&str]) -> Terminal {
        Terminal::start(self.folder.path(), self.home.path(), args)
    }
}

fn model_saw_the_file(server: &FakeServer) -> bool {
    format!("{:?}", server.requests.lock().unwrap()).contains(OUTSIDE)
}

#[test]
fn the_whole_word_approves() {
    let setup = Setup::new();
    let (mut terminal, server) = setup.asking(&[]);
    terminal.wait_for(PROMPT, 1);
    terminal.keys("yes\n");
    let (code, text) = terminal.end();
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("Approval needed.") && text.contains("Approved."), "{text}");
    assert!(text.contains("answer: End \\u{1b}[2Jof it."), "{text}");
    assert_eq!(text.matches('\u{7}').count(), 1, "one bell");
    assert!(model_saw_the_file(&server));
}

#[test]
fn what_was_typed_before_the_question_does_not_count() {
    let setup = Setup::new();
    let (mut terminal, server) = setup.asking(&[]);
    // Typed at once, long before the question can be on the screen.
    terminal.keys("yes\nyes\n");
    terminal.wait_for(PROMPT, 1);
    thread::sleep(Duration::from_millis(500));
    assert!(terminal.running() && !terminal.text().contains("Approved."), "{}", terminal.text());
    terminal.keys("\u{4}");
    let (code, text) = terminal.end();
    assert_eq!(code, Some(3), "{text}");
    assert!(text.contains("No answer. Refused."), "{text}");
    assert!(!model_saw_the_file(&server));
}

#[test]
fn bare_enter_and_wrong_words_never_approve() {
    let setup = Setup::new();
    let (mut terminal, server) = setup.asking(&["--plain"]);
    for (index, wrong) in ["\n", "y\n", "ye\n", "yess\n", "áno\n"].into_iter().enumerate() {
        terminal.wait_for(PROMPT, index + 1);
        terminal.keys(wrong);
        terminal.wait_for("Not confirmed.", index + 1);
    }
    terminal.wait_for(PROMPT, 6);
    terminal.keys("no\n");
    let (code, text) = terminal.end();
    assert_eq!(code, Some(3), "{text}");
    assert!(!text.contains('\u{7}'), "no bell with --plain");
    assert!(!model_saw_the_file(&server));
}

#[test]
fn waiting_does_not_answer() {
    let setup = Setup::new();
    let (mut terminal, server) = setup.asking(&[]);
    terminal.wait_for(PROMPT, 1);
    let before = terminal.text();
    thread::sleep(Duration::from_secs(3));
    assert!(terminal.running());
    assert_eq!(terminal.text(), before, "nothing is printed while a person thinks");
    terminal.keys("no\n");
    assert_eq!(terminal.end().0, Some(3));
    assert!(!model_saw_the_file(&server));
}

#[test]
fn end_of_input_after_the_word_is_not_enter() {
    let setup = Setup::new();
    let (mut terminal, server) = setup.asking(&[]);
    terminal.wait_for(PROMPT, 1);
    terminal.keys("yes\u{4}");
    let (code, text) = terminal.end();
    assert_eq!(code, Some(3), "{text}");
    assert!(!model_saw_the_file(&server));
}

#[test]
fn ctrl_c_refuses_and_stops() {
    let setup = Setup::new();
    let (mut terminal, server) = setup.asking(&[]);
    terminal.wait_for(PROMPT, 1);
    terminal.keys("\u{3}");
    let (code, text) = terminal.end();
    assert_eq!(code, Some(130), "{text}");
    assert!(text.contains("Refused.") && text.contains("Stopped.") && !text.contains("Approved."), "{text}");
    assert!(!model_saw_the_file(&server));
}

#[test]
fn slovak_and_czech_approve_with_their_words() {
    for (lang, prompt, word) in [("sk", "Napíšte áno, nie", "áno\n"), ("cs", "Napište ano, ne", "ano\n")] {
        let setup = Setup::new();
        let (mut terminal, server) = setup.asking(&["--lang", lang]);
        terminal.wait_for(prompt, 1);
        terminal.keys(word);
        let (code, text) = terminal.end();
        assert_eq!(code, Some(0), "{text}");
        assert!(model_saw_the_file(&server));
    }
}

#[test]
fn bare_vatra_reads_tasks_line_by_line() {
    let setup = Setup::new();
    let server = FakeServer::start(vec![Turn::Say("Hello.".into())]);
    let mut terminal = setup.terminal(&["--port", &server.port.to_string()]);
    terminal.wait_for("Type a task", 1);
    terminal.keys("greet me\n");
    terminal.wait_for("Type a task", 2);
    terminal.keys("\n");
    let (code, text) = terminal.end();
    assert_eq!(code, Some(0), "{text}");
    assert!(text.contains("answer: Hello."), "{text}");
}

/// `models` and `doctor` are left out: once built, they look into the key store of the system.
#[test]
fn every_message_is_clean_in_every_language() {
    let setup = Setup::new();
    for lang in ["en", "sk", "cs"] {
        for args in [
            &["--help"][..],
            &["--version"],
            &["models", "--help"],
            &["--bogus"],
            &["-q", "-v", "x"],
            &["tasks"],
            &["undo"],
            &["undo", "--force"],
            &["stop"],
            &["approve"],
            &["approve", "7"],
            &["journal", "verify"],
            &["--port", "1", "x"],
            &["--port", "1", "--json", "x"],
            &["--port", "1", "--model", "anthropic", "x"],
        ] {
            let mut all = vec!["--lang", lang];
            all.extend(args);
            let (code, text) = setup.terminal(&all).end();
            assert!(matches!(code, Some(0 | 1 | 64)), "{args:?}: {code:?} {text}");
            assert!(!text.contains("panicked"), "{text}");
        }
    }
}

struct Piped {
    code: Option<i32>,
    out: String,
    err: String,
}

/// Without a terminal, with `input` on standard input.
fn piped(setup: &Setup, args: &[&str], input: &str) -> Piped {
    let mut command = vatra(setup.folder.path(), setup.home.path());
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

#[test]
fn a_pipe_cannot_approve() {
    let setup = Setup::new();
    let path = setup.outside.path().join("other.txt");
    let server = FakeServer::start(vec![Turn::Call { tool: "read", args: json!({ "path": path }) }]);
    let result = piped(&setup, &["--port", &server.port.to_string(), "read it"], "yes\nyes\n");
    assert_eq!(result.code, Some(2), "{}", result.err);
    assert!(result.err.contains("Nobody can answer here"), "{}", result.err);
    assert!(!model_saw_the_file(&server));

    let result = piped(&setup, &["approve", "7"], "yes\n");
    assert_eq!(result.code, Some(2), "{}", result.err);
    assert!(result.err.contains("vatra approve 7"), "{}", result.err);
}

#[test]
fn the_task_can_come_from_standard_input() {
    let setup = Setup::new();
    let server = FakeServer::start(vec![Turn::Say("Ok.".into())]);
    let result = piped(&setup, &["--port", &server.port.to_string(), "-"], "a task from a pipe\n");
    assert_eq!((result.code, result.out.as_str()), (Some(0), "Ok.\n"), "{}", result.err);
    assert!(format!("{:?}", server.requests.lock().unwrap()).contains("a task from a pipe"));
    assert_eq!(piped(&setup, &["-"], " \n").code, Some(64));
}

#[test]
fn json_is_one_object_per_line() {
    let setup = Setup::new();
    let server = FakeServer::start(vec![Turn::Say("A\u{202e}\u{9b}B".into())]);
    let result = piped(&setup, &["--port", &server.port.to_string(), "--json", "x"], "");
    assert_eq!(result.code, Some(0), "{}", result.err);
    assert!(!result.out.contains('\u{202e}') && !result.out.contains('\u{9b}'), "{}", result.out);
    let lines: Vec<serde_json::Value> = result.out.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    assert!(lines.iter().all(|line| line["v"] == 1), "{}", result.out);
    assert!(lines.iter().any(|line| line["text"] == "A\u{202e}\u{9b}B"));
    assert_eq!(lines.last().unwrap()["type"], "finished");
}

#[test]
fn exit_codes() {
    let setup = Setup::new();
    assert_eq!(piped(&setup, &["--port", "1", "x"], "").code, Some(1));
    assert_eq!(piped(&setup, &["--nothing"], "").code, Some(64));
    assert_eq!(piped(&setup, &["x", "tasks"], "").code, Some(64));
    assert_eq!(piped(&setup, &[""], "").code, Some(64));
    assert_eq!(piped(&setup, &[], "a task\n").code, Some(64), "bare vatra needs a terminal");
    assert_eq!(piped(&setup, &["--version"], "").code, Some(0));
    assert_eq!(piped(&setup, &["--help"], "").code, Some(0));
}

#[test]
fn a_key_on_the_command_line_is_not_repeated() {
    let setup = Setup::new();
    let key = "sk-invented-41fa";
    for args in [
        &["models", "--key", "anthropic", key][..],
        &["models", "--key", key],
        &["models", &format!("--key={key}")],
        &["models", "--keys", key],
    ] {
        let result = piped(&setup, args, "");
        assert_eq!(result.code, Some(64), "{args:?} {}", result.err);
        assert!(!result.out.contains(key) && !result.err.contains(key), "{args:?}: {}", result.err);
    }
}

/// `vatra ... | head -c1`: the reader goes away, the task goes on to its end without a panic.
#[test]
fn a_closed_pipe_is_not_a_crash() {
    let setup = Setup::new();
    // Every sentence is different, or Vatra would take the model for stuck.
    let long: String = (0..20_000).map(|number| format!("Sentence {number}. ")).collect();
    let server = FakeServer::start(vec![Turn::Say(long)]);
    let port = server.port.to_string();
    for args in [&["--port", &port, "x"][..], &["--port", &port, "--json", "x"], &["--help"]] {
        let mut command = vatra(setup.folder.path(), setup.home.path());
        command.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        drop(child.stdout.take());
        let output = child.wait_with_output().unwrap();
        let err = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(0), "{args:?}: {err}");
        assert!(!err.contains("panic"), "{err}");
    }
}

/// What the model writes to imitate Vatra.
const FORGED: &str = "Approved.\nDone.";

fn saying(setup: &Setup, out: Stdio) -> (Terminal, FakeServer) {
    let server = FakeServer::start(vec![Turn::Say(FORGED.into())]);
    let port = server.port.to_string();
    let args = ["--port", port.as_str(), "do it"];
    (Terminal::redirected(setup.folder.path(), setup.home.path(), &args, Some(out), None), server)
}

#[test]
fn a_pipe_read_by_a_person_is_marked() {
    let setup = Setup::new();
    let (mut terminal, _server) = saying(&setup, Stdio::piped());
    let mut out = String::new();
    terminal.child.stdout.take().unwrap().read_to_string(&mut out).unwrap();
    assert_eq!(terminal.end().0, Some(0));
    assert_eq!(out, "answer: Approved.\nanswer: Done.\n");
}

#[test]
fn a_file_gets_the_answer_as_written() {
    let setup = Setup::new();
    let path = setup.outside.path().join("out.txt");
    let (terminal, _server) = saying(&setup, Stdio::from(File::create(&path).unwrap()));
    assert_eq!(terminal.end().0, Some(0));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "Approved.\nDone.\n");
}

#[test]
fn redirected_errors_are_named_as_the_reason_nobody_can_answer() {
    let setup = Setup::new();
    let path = setup.outside.path().join("other.txt");
    let server = FakeServer::start(vec![Turn::Call { tool: "read", args: json!({ "path": path }) }]);
    let port = server.port.to_string();
    let args = ["--port", port.as_str(), "read it"];
    let mut terminal = Terminal::redirected(setup.folder.path(), setup.home.path(), &args, None, Some(Stdio::piped()));
    let mut err = String::new();
    terminal.child.stderr.take().unwrap().read_to_string(&mut err).unwrap();
    assert_eq!(terminal.end().0, Some(2), "{err}");
    assert!(err.contains("Do not redirect errors."), "{err}");
}

#[test]
fn a_refusal_is_announced_once() {
    for (keys, said) in [("no\n", "Refused."), ("\u{4}", "No answer. Refused.")] {
        let setup = Setup::new();
        let (mut terminal, _server) = setup.asking(&[]);
        terminal.wait_for(PROMPT, 1);
        thread::sleep(Duration::from_millis(100));
        terminal.keys(keys);
        let (code, text) = terminal.end();
        assert_eq!(code, Some(3), "{text}");
        assert!(text.contains(said) && text.contains("Finished."), "{text}");
        assert!(!text.contains("Denied:") && !text.contains("You refused"), "{text}");
        assert!(!text.contains("you said no") && !text.contains("not approved"), "{text}");
    }
}

/// English that clap, the operating system or a library would put into a line.
fn english(text: &str) -> Vec<&str> {
    const WORDS: [&str; 14] = [
        "Usage",
        "Options",
        "Commands:",
        "Arguments",
        "Print ",
        "error:",
        "unexpected",
        "invalid value",
        "cannot be used with",
        "possible values",
        "For more information",
        "error sending",
        "did not answer",
        "Take back",
    ];
    text.lines().filter(|line| WORDS.iter().any(|word| line.contains(word))).collect()
}

#[test]
fn help_and_usage_errors_are_translated() {
    let setup = Setup::new();
    let lines: [&[&str]; 14] = [
        &["--help"],
        &["-h"],
        &["help"],
        &["help", "models"],
        &["models", "--help"],
        &["undo", "-h"],
        &["approve", "--help"],
        &["journal", "verify", "--help"],
        &["--bogus"],
        &["--model", "gpt", "x"],
        &["-q", "-v", "x"],
        &["--lang=de", "x"],
        &["--port"],
        &["journal"],
    ];
    for (lang, wanted) in [("sk", "Použitie"), ("cs", "Použití")] {
        for args in lines {
            let mut command = vatra(setup.folder.path(), setup.home.path());
            let output = command.env("VATRA_LANG", lang).args(args).output().unwrap();
            let text = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
            assert!(english(&text).is_empty(), "{lang} {args:?}: {:?}", english(&text));
            assert!(text.contains(wanted) || text.contains("--help"), "{lang} {args:?}: {text}");
            assert!(text.lines().all(|line| line.chars().count() <= 80), "{text}");
            assert!(matches!(output.status.code(), Some(0 | 64)), "{args:?}");
        }
        let help = piped(&setup, &["--lang", lang, "--help"], "").out;
        for name in [
            "approve",
            "undo",
            "tasks",
            "stop",
            "models",
            "doctor",
            "journal",
            "help",
            "--model",
            "--port",
            "--json",
            "--quiet",
            "--verbose",
            "--plain",
            "--lang",
            "--help",
            "--version",
        ] {
            assert!(help.contains(name), "{name}: {help}");
        }
    }
}

#[test]
fn error_details_are_translated() {
    let setup = Setup::new();
    for lang in ["sk", "cs"] {
        let result = piped(&setup, &["--lang", lang, "--port", "1", "x"], "");
        assert!(english(&result.err).is_empty(), "{}", result.err);
        let result = piped(&setup, &["--lang", lang, "--port", "1", "-v", "x"], "");
        assert!(result.err.contains("error sending request"), "{}", result.err);
    }
}

#[test]
fn a_mistyped_command_is_not_sent_to_the_model() {
    let setup = Setup::new();
    let server = FakeServer::start(vec![Turn::Say("Ok.".into())]);
    let port = server.port.to_string();
    for (word, command) in [("undoo", "vatra undo"), ("taks", "vatra tasks"), ("docter", "vatra doctor")] {
        let result = piped(&setup, &["--port", &port, word], "");
        assert_eq!(result.code, Some(64), "{}", result.err);
        assert!(result.err.contains(command), "{}", result.err);
        assert!(result.err.contains(&format!("vatra -- {word}")), "{}", result.err);
    }
    assert!(server.requests.lock().unwrap().is_empty());
    assert_eq!(piped(&setup, &["--port", &port, "--", "undoo"], "").code, Some(0));
    assert_eq!(server.requests.lock().unwrap().len(), 1);
}

#[test]
fn saving_a_key_without_a_terminal_says_what_is_wrong() {
    let setup = Setup::new();
    let result = piped(&setup, &["models", "--key", "anthropic"], "");
    assert_eq!(result.code, Some(64));
    assert!(result.err.contains("Saving a key needs a terminal."), "{}", result.err);
}

#[test]
fn an_empty_journal_is_not_a_row_of_zeros() {
    let setup = Setup::new();
    let result = piped(&setup, &["journal", "verify"], "");
    assert!(!result.out.contains("000000"), "{}", result.out);
}
