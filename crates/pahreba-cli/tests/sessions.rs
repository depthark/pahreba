//! Work that goes on when nobody watches, with real processes.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::panic, reason = "a failed step must fail the test")]

mod common;

use std::{
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};

use common::{PATIENCE, PROMPT, Piped, Setup, model_saw_the_file, piped};
use pahreba_evals::fake_server::{FakeServer, Turn};
use serde_json::json;

const CANARY: &str = "sk-ant-api03-CANARY-invented-0000000000000000000000000000";

fn call(setup: &Setup, args: &[&str]) -> Piped {
    piped(setup, args, "")
}

#[track_caller]
fn wait_until(setup: &Setup, state: &str) -> String {
    let start = Instant::now();
    loop {
        let out = call(setup, &["sessions"]).out;
        if out.contains(state) {
            return out;
        }
        assert!(start.elapsed() < PATIENCE, "never {state:?}: {out}");
        thread::sleep(Duration::from_millis(50));
    }
}

fn files(folder: &Path) -> Vec<PathBuf> {
    let mut all = Vec::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.file_type().unwrap().is_dir() { all.extend(files(&entry.path())) } else { all.push(entry.path()) }
    }
    all
}

#[test]
fn work_goes_on_without_a_terminal_and_takes_more_messages() {
    let setup = Setup::new();
    let notes = setup.folder.path().join("notes.txt");
    let edit = |old, new| Turn::Call { tool: "edit", args: json!({ "path": "notes.txt", "old": old, "new": new }) };
    std::fs::write(&notes, "one\n").unwrap();
    let server = FakeServer::start(vec![
        edit("one", "two"),
        Turn::Say("First done.\n".into()),
        edit("two", "three"),
        Turn::Say("Second done.\n".into()),
        Turn::Say("Third done.\n".into()),
    ]);
    let port = server.port.to_string();

    let started = call(&setup, &["--port", &port, "start", "change the notes", "--name", "notes"]);
    assert_eq!(started.code, Some(0), "{}", started.err);
    assert!(started.out.contains("Working in the background: notes"), "{}", started.out);
    let line = wait_until(&setup, "waits for a message");
    assert!(line.contains("notes: waits for a message."), "{line}");
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), "two\n");

    assert_eq!(call(&setup, &["say", "notes", "once more"]).code, Some(0));
    let start = Instant::now();
    while std::fs::read_to_string(&notes).unwrap() != "three\n" {
        assert!(start.elapsed() < PATIENCE);
        thread::sleep(Duration::from_millis(20));
    }
    wait_until(&setup, "waits for a message");
    let requests = format!("{:?}", server.requests.lock().unwrap());
    assert!(requests.contains("change the notes") && requests.contains("once more"), "{requests}");

    // The whole story can be read later, in order.
    let shown = call(&setup, &["attach", "notes", "--all"]);
    let at = |text: &str| shown.err.find(text).unwrap_or_else(|| panic!("no {text:?} in {}", shown.err));
    assert!(at("You: change the notes") < at("You: once more"));
    assert_eq!(shown.out, "First done.\nSecond done.\n");
    assert!(shown.err.contains("notes goes on in the background"), "{}", shown.err);

    // An ended session goes on in a new process and still knows what was said.
    assert_eq!(call(&setup, &["end", "notes"]).code, Some(0));
    wait_until(&setup, "notes: finished");
    assert_eq!(call(&setup, &["say", "notes", "and again"]).code, Some(0));
    wait_until(&setup, "waits for a message");
    assert_eq!(call(&setup, &["sessions"]).out.lines().count(), 1, "the same session");
    let whole = call(&setup, &["attach", "notes", "--all"]);
    assert!(whole.err.contains("You: change the notes") && whole.err.contains("You: and again"), "{}", whole.err);
    let last = format!("{:?}", server.requests.lock().unwrap().last().unwrap());
    assert!(last.contains("change the notes") && last.contains("and again"), "{last}");
    assert!(files(&setup.home.path().join(".pahreba/orders")).is_empty());

    // Undo works between messages and takes back the last change.
    assert_eq!(call(&setup, &["undo"]).code, Some(0));
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), "two\n");
}

#[test]
fn a_closed_terminal_leaves_the_question_open() {
    let setup = Setup::new();
    let (terminal, server) = setup.asking(&[]);
    terminal.wait_for(PROMPT, 1);
    // Ends the program that showed it, as closing the window does.
    drop(terminal);
    wait_until(&setup, "needs your decision");
    assert!(!model_saw_the_file(&server));

    // Without a person it only says what is needed.
    let nobody = call(&setup, &["approve"]);
    assert_eq!(nobody.code, Some(2), "{}", nobody.err);
    assert!(nobody.err.contains("pahreba approve"), "{}", nobody.err);

    let mut person = setup.terminal(&["approve"]);
    person.wait_for(PROMPT, 1);
    person.keys("yes\n");
    let (code, text) = person.end();
    assert_eq!(code, Some(0), "{text}");
    assert!(model_saw_the_file(&server));
}

#[test]
fn two_terminals_and_one_answer() {
    let setup = Setup::new();
    let (first, server) = setup.asking(&[]);
    first.wait_for(PROMPT, 1);
    let mut second = setup.terminal(&["attach"]);
    second.wait_for(PROMPT, 1);
    second.keys("yes\n");
    second.wait_for("End", 1);
    assert!(model_saw_the_file(&server));
    // The other terminal stops asking by itself and shows how the task ended.
    first.wait_for("already answered", 1);
    first.wait_for("End", 1);
    assert_eq!(first.end().0, Some(0));
}

#[test]
fn a_waiting_terminal_shows_the_work_that_others_start() {
    let setup = Setup::new();
    let server = FakeServer::start(vec![Turn::Say("First.\n".into()), Turn::Say("Second.\n".into())]);
    let started = call(&setup, &["--port", &server.port.to_string(), "start", "begin", "--name", "s"]);
    assert_eq!(started.code, Some(0), "{}", started.err);
    let terminal = setup.terminal(&["attach", "s"]);
    terminal.wait_for("Next message?", 1);
    assert_eq!(call(&setup, &["say", "s", "from elsewhere"]).code, Some(0));
    terminal.wait_for("You: from elsewhere", 1);
    terminal.wait_for("Second.", 1);
    terminal.wait_for("Next message?", 2);
    // The end is noticed too, although nobody typed anything.
    assert_eq!(call(&setup, &["end", "s"]).code, Some(0));
    terminal.wait_for("The session is over.", 1);
    assert_eq!(terminal.end().0, Some(0));
}

#[test]
fn a_worktree_keeps_the_project_untouched() {
    let setup = Setup::new();
    let project = setup.folder.path().join("project");
    std::fs::create_dir(&project).unwrap();
    std::fs::write(project.join("a.txt"), "one\n").unwrap();
    let git = |args: &[&str]| {
        let who = ["-c", "user.name=T", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"];
        assert!(Command::new("git").args(who).args(args).current_dir(&project).status().unwrap().success(), "{args:?}");
    };
    git(&["init", "-q"]);
    // A hostile project: this must not run.
    let hook = project.join(".git/hooks/post-checkout");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, format!("#!/bin/sh\ntouch {}/ran\n", project.display())).unwrap();
    std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    git(&["add", "a.txt"]);
    git(&["commit", "-qm", "first"]);
    let server = FakeServer::start(vec![
        Turn::Call { tool: "edit", args: json!({ "path": "a.txt", "old": "one", "new": "two" }) },
        Turn::Say("Done.".into()),
    ]);
    let mut start = common::pahreba(&project, setup.home.path());
    let path = std::env::var_os("PATH").unwrap();
    start.env("PATH", path).args(["--port", &server.port.to_string(), "start", "change a", "--worktree"]);
    let output = start.output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    wait_until(&setup, "waits for a message");

    assert_eq!(std::fs::read_to_string(project.join("a.txt")).unwrap(), "one\n");
    assert!(!project.join("ran").exists(), "a hook of the project ran");
    let copies = files(&setup.folder.path().join("project.worktrees"));
    let copy = copies.iter().find(|path| path.ends_with("a.txt")).unwrap();
    assert_eq!(std::fs::read_to_string(copy).unwrap(), "two\n");
}

#[test]
fn a_key_is_not_kept_in_the_history() {
    let setup = Setup::new();
    let half = CANARY.len() / 2;
    let server = FakeServer::start(vec![Turn::Say(format!("It is {}{}.\n", &CANARY[..half], &CANARY[half..]))]);
    let task = format!("use {CANARY} please");
    let started = call(&setup, &["--port", &server.port.to_string(), "start", &task, "--name", "key"]);
    assert_eq!(started.code, Some(0), "{}", started.err);
    wait_until(&setup, "waits for a message");
    for file in files(&setup.home.path().join(".pahreba")) {
        let bytes = std::fs::read(&file).unwrap_or_default();
        assert!(!bytes.windows(CANARY.len()).any(|part| part == CANARY.as_bytes()), "{}", file.display());
    }
}

#[test]
fn a_session_that_cannot_work_says_why() {
    let setup = Setup::new();
    // Nothing listens there.
    let started = call(&setup, &["--port", "9", "start", "anything", "--name", "none"]);
    assert_eq!(started.code, Some(0), "{}", started.err);
    let line = wait_until(&setup, "ended with an error");
    assert!(line.contains("none"), "{line}");
    let shown = call(&setup, &["attach", "none"]);
    assert_eq!(shown.code, Some(1), "{}", shown.err);
    assert!(shown.err.contains("127.0.0.1:9") || shown.err.contains("model"), "{}", shown.err);
    assert_eq!(call(&setup, &["end", "none", "--remove"]).code, Some(0));
    assert_eq!(call(&setup, &["sessions"]).out, "");
    assert_eq!(call(&setup, &["say", "none", "hello"]).code, Some(1));
}

#[test]
fn a_waiting_question_names_the_session_that_holds_the_folder() {
    let setup = Setup::new();
    let path = setup.outside.path().join("other.txt");
    std::fs::write(setup.folder.path().join("notes.txt"), "one\n").unwrap();
    let server = FakeServer::start(vec![
        Turn::Call { tool: "edit", args: json!({ "path": "notes.txt", "old": "one", "new": "two" }) },
        Turn::Say("Changed.".into()),
        Turn::Call { tool: "read", args: json!({ "path": path }) },
        Turn::Say("Never.".into()),
        Turn::Say("Never.".into()),
    ]);
    let port = server.port.to_string();
    // Something to take back, from before.
    assert_eq!(call(&setup, &["--port", &port, "change it"]).code, Some(0));
    let started = call(&setup, &["--port", &port, "start", "read it", "--name", "holder"]);
    assert_eq!(started.code, Some(0), "{}", started.err);
    wait_until(&setup, "needs your decision");
    let advice = "session holder is working in this folder and waits for you. To answer: pahreba attach holder. \
                  To stop only it: pahreba end holder";

    let second = call(&setup, &["--port", &port, "start", "another", "--name", "late"]);
    assert_eq!(second.code, Some(1), "{}{}", second.out, second.err);
    assert!(second.err.contains(advice) && !second.out.contains("Working in the background"), "{}", second.err);
    assert_eq!(call(&setup, &["sessions"]).out.lines().count(), 1, "nothing is left of the second");

    let piped = call(&setup, &["--port", &port, "a task here"]);
    assert_eq!(piped.code, Some(1), "{}", piped.err);
    assert!(piped.err.contains(advice), "{}", piped.err);

    let undo = call(&setup, &["undo"]);
    assert_eq!(undo.code, Some(1), "{}{}", undo.out, undo.err);
    assert!(undo.err.contains(advice), "{}", undo.err);
}

#[test]
fn ending_and_stopping_say_what_happened() {
    let setup = Setup::new();
    let path = setup.outside.path().join("other.txt");
    let read = || Turn::Call { tool: "read", args: json!({ "path": path }) };
    let server = FakeServer::start(vec![Turn::Say("Ok.".into()), Turn::Say("Again.".into()), read()]);
    let port = server.port.to_string();
    let start = |name: &str| call(&setup, &["--port", &port, "start", "do it", "--name", name]);
    assert_eq!(start("first").code, Some(0));
    wait_until(&setup, "waits for a message");
    // The list names neither Pahreba's own kind nor the folder we are in.
    assert_eq!(call(&setup, &["sessions"]).out, "first: waits for a message.\n");
    let elsewhere = piped(&Setup::new(), &["sessions"], "");
    assert_eq!(elsewhere.out, "");

    assert!(call(&setup, &["end", "first"]).err.contains("Stopped: first"));
    let again = call(&setup, &["end", "first"]);
    assert_eq!(again.code, Some(0));
    assert_eq!(again.err, "first has already ended\n");
    assert_eq!(call(&setup, &["say", "first", "once more"]).err, "first goes on again with your message.\n");
    wait_until(&setup, "waits for a message");
    assert!(call(&setup, &["end", "first"]).err.contains("Stopped: first"));

    assert_eq!(start("second").code, Some(0));
    wait_until(&setup, "needs your decision");
    assert_eq!(call(&setup, &["stop"]).code, Some(0));
    let listed = wait_until(&setup, "second: stopped.");
    assert!(!listed.contains("error"), "{listed}");
}

#[test]
fn attaching_says_that_another_session_waits_too() {
    let setup = Setup::new();
    let path = setup.outside.path().join("other.txt");
    let server = FakeServer::start(vec![Turn::Call { tool: "read", args: json!({ "path": path }) }]);
    let other = FakeServer::start(vec![Turn::Call { tool: "read", args: json!({ "path": path }) }]);
    for (name, server) in [("one", &server), ("two", &other)] {
        // Each in its own folder, or the second could not work.
        let folder = setup.folder.path().join(name);
        std::fs::create_dir(&folder).unwrap();
        let args = ["--port", &server.port.to_string(), "start", "read it", "--name", name];
        let out = common::pahreba(&folder, setup.home.path()).args(args).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    }
    let start = Instant::now();
    while call(&setup, &["sessions"]).out.matches("needs your decision").count() < 2 {
        assert!(start.elapsed() < PATIENCE);
        thread::sleep(Duration::from_millis(50));
    }
    let terminal = setup.terminal(&["attach", "one"]);
    terminal.wait_for("One more session waits for your decision: pahreba attach two", 1);
}

#[test]
fn a_worktree_is_named_after_its_session_and_is_kept() {
    let setup = Setup::new();
    let project = setup.folder.path().join("project");
    std::fs::create_dir(&project).unwrap();
    let path = std::env::var_os("PATH").unwrap();
    let run = |args: &[&str]| {
        let mut command = common::pahreba(&project, setup.home.path());
        let out = command.env("PATH", &path).env("GIT_CEILING_DIRECTORIES", setup.folder.path()).args(args).output();
        let out = out.unwrap();
        (out.status.code(), String::from_utf8(out.stderr).unwrap())
    };
    let (code, err) = run(&["--port", "9", "start", "x", "--worktree"]);
    assert_eq!((code, err.as_str()), (Some(1), "Error: --worktree needs a Git repository.\n"));

    let git = |args: &[&str]| {
        let who = ["-c", "user.name=T", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"];
        assert!(Command::new("git").args(who).args(args).current_dir(&project).status().unwrap().success(), "{args:?}");
    };
    git(&["init", "-q"]);
    git(&["commit", "-qm", "first", "--allow-empty"]);
    let trees = setup.folder.path().join("project.worktrees");
    assert_eq!(run(&["--port", "9", "start", "x", "--worktree", "--name", "wt"]).0, Some(0));
    wait_until(&setup, "ended with an error");
    let (code, err) = run(&["end", "wt", "--remove"]);
    assert_eq!(code, Some(0), "{err}");
    let kept = format!("{} and the branch pahreba/wt are kept.", trees.canonicalize().unwrap().join("wt").display());
    assert!(err.contains(&kept), "{err}");
    // The name is taken now, and a name that is no safe file name is not used at all.
    for name in ["wt", "../up"] {
        assert_eq!(run(&["--port", "9", "start", "x", "--worktree", "--name", name]).0, Some(0));
    }
    let mut made: Vec<String> =
        std::fs::read_dir(&trees).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
    made.sort_by_key(String::len);
    assert_eq!(made.len(), 3, "{made:?}");
    assert!(made.contains(&"wt".to_owned()) && made.iter().any(|name| name.starts_with("wt-")), "{made:?}");
    assert!(made.iter().all(|name| !name.contains('.')), "{made:?}");
}
