//! Search, export, branch and `--wait`, with real processes.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::panic, reason = "a failed step must fail the test")]

mod common;

use std::{
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

use common::{OUTSIDE, PATIENCE, PROMPT, Piped, Setup, piped};
use serde_json::{Value, json};
use stayput_evals::fake_server::{FakeServer, Turn};

fn call(setup: &Setup, args: &[&str]) -> Piped {
    piped(setup, args, "")
}

#[track_caller]
fn ok(setup: &Setup, args: &[&str]) -> Piped {
    let got = call(setup, args);
    assert_eq!(got.code, Some(0), "{args:?}: {} {}", got.out, got.err);
    got
}

fn say(text: &str) -> Turn {
    Turn::Say(text.to_owned())
}

fn lines(text: &str) -> Vec<Value> {
    text.lines().map(|line| serde_json::from_str(line).unwrap_or_else(|_| panic!("not JSON: {line}"))).collect()
}

fn session(setup: &Setup, name: &str) -> Value {
    let all = lines(&ok(setup, &["sessions", "--json", "--all"]).out);
    all.into_iter().find(|one| one["name"] == name).unwrap_or_else(|| panic!("no session {name}"))
}

fn history_of(setup: &Setup, name: &str) -> PathBuf {
    let id = session(setup, name)["id"].as_str().unwrap().to_owned();
    setup.home.path().join(".stayput/sessions").join(id).join("events.jsonl")
}

#[track_caller]
fn wait_for_state(setup: &Setup, name: &str, state: &str) {
    let start = Instant::now();
    while session(setup, name)["state"] != state {
        assert!(start.elapsed() < PATIENCE, "{name} never {state}");
        thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_script_gets_the_answer_and_nothing_else_on_standard_output() {
    let setup = Setup::new();
    let server = FakeServer::start(vec![say("First answer.\n"), say("Second answer.\n"), say("Third answer.\n")]);
    let port = server.port.to_string();

    let first = ok(&setup, &["--port", &port, "start", "begin", "--name", "s", "--wait"]);
    assert_eq!(first.out, "First answer.\n");
    assert!(first.err.contains("Session: s") && first.err.contains("Done."), "{}", first.err);
    assert_eq!(session(&setup, "s")["state"], "done", "no process stays behind");

    // A session that is over is woken, and only the new answer is printed.
    let second = ok(&setup, &["say", "s", "go on", "--wait"]);
    assert_eq!(second.out, "Second answer.\n");
    assert_eq!(session(&setup, "s")["state"], "done");

    // One that runs stays running.
    ok(&setup, &["say", "s", "and on"]);
    wait_for_state(&setup, "s", "idle");
    let third = ok(&setup, &["say", "s", "once more", "--wait"]);
    assert_eq!(third.out, "Done.\n", "{}", third.err);
    assert_eq!(session(&setup, "s")["state"], "idle");
}

#[test]
fn json_lines_have_the_form_of_a_task_without_a_session() {
    let setup = Setup::new();
    let server = FakeServer::start(vec![say("An answer.\n")]);
    let port = server.port.to_string();
    let got = ok(&setup, &["--port", &port, "--json", "start", "begin", "--name", "j", "--wait"]);
    let all = lines(&got.out);
    assert_eq!(all[0]["type"], "session");
    assert_eq!(all[0]["name"], "j");
    let kinds: Vec<_> = all.iter().map(|line| line["type"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["session", "started", "text", "finished"], "{}", got.out);
    let task = session(&setup, "j")["task"].clone();
    for line in &all[1..] {
        assert_eq!((&line["v"], &line["task"]), (&json!(1), &task), "{line}");
    }
}

#[test]
fn a_question_ends_the_waiting_with_code_2_and_nothing_approves_it() {
    let setup = Setup::new();
    let path = setup.outside.path().join("other.txt");
    let server = FakeServer::start(vec![Turn::Call { tool: "read", args: json!({ "path": path }) }, say("Read.\n")]);
    let port = server.port.to_string();
    // A script that pipes "yes" into it approves nothing.
    let got = piped(&setup, &["--port", &port, "start", "read it", "--name", "q", "--wait"], "yes\nyes\n");
    assert_eq!(got.code, Some(2), "{}", got.err);
    assert!(got.err.contains("stayput attach q") && got.out.is_empty(), "{} {}", got.out, got.err);
    assert_eq!(session(&setup, "q")["state"], "blocked");
    assert!(!format!("{:?}", server.requests.lock().unwrap()).contains(OUTSIDE));

    // Another message waits behind the question.
    let more = call(&setup, &["say", "q", "also this", "--wait"]);
    assert_eq!(more.code, Some(2), "{}", more.err);

    let mut person = setup.terminal(&["attach", "q"]);
    person.wait_for(PROMPT, 1);
    person.keys("yes\n");
    person.wait_for("Next message?", 1);
}

#[test]
fn a_task_that_cannot_work_ends_with_code_1() {
    let setup = Setup::new();
    let got = call(&setup, &["--port", "9", "start", "begin", "--name", "n", "--wait"]);
    assert_eq!(got.code, Some(1), "{}", got.err);
    assert!(got.out.is_empty() && got.err.contains("Error:"), "{} {}", got.out, got.err);
}

#[test]
fn work_that_is_cut_short_is_not_done() {
    let setup = Setup::new();
    let sleep = Turn::Call { tool: "run", args: json!({ "command": "sleep 30" }) };
    let server = FakeServer::start(vec![sleep]);
    let port = server.port.to_string();
    thread::scope(|scope| {
        let waiting = scope.spawn(|| call(&setup, &["--port", &port, "start", "sleep", "--name", "c", "--wait"]));
        let start = Instant::now();
        while server.requests.lock().unwrap().is_empty() {
            assert!(start.elapsed() < PATIENCE);
            thread::sleep(Duration::from_millis(20));
        }
        ok(&setup, &["end", "c"]);
        let got = waiting.join().unwrap();
        assert_eq!(got.code, Some(130), "{}", got.err);
    });
}

#[test]
fn search_finds_lines_and_starts_nothing() {
    let setup = Setup::new();
    let many: String = (1..=60).map(|n| format!("needle number {n}\n")).collect();
    let server = FakeServer::start(vec![say("Déjà vu, señor\u{1b}[2J.\n"), say(&many)]);
    let port = server.port.to_string();
    ok(&setup, &["--port", &port, "start", "tell about horses", "--name", "old", "--wait"]);
    ok(&setup, &["--port", &port, "start", "Needles please", "--name", "new", "--wait"]);

    let horse = ok(&setup, &["search", "DEJA VU, SENOR"]);
    assert_eq!(horse.out, "old, Stayput: Déjà vu, señor\\u{1b}[2J.\n");
    assert_eq!(ok(&setup, &["search", "horses"]).out, "old, you: tell about horses\n");

    // Newest session first, at most 50, then how many more.
    let got = ok(&setup, &["search", "needle"]);
    let hits: Vec<_> = got.out.lines().collect();
    assert_eq!(hits.len(), 50);
    assert_eq!(hits[0], "new, you: Needles please");
    assert_eq!(hits[1], "new, Stayput: needle number 1");
    assert!(got.err.contains("11 more lines"), "{}", got.err);
    let one = ok(&setup, &["search", "o", "--name", "old"]);
    assert!(one.out.lines().all(|line| line.starts_with("old, ")) && !one.out.is_empty(), "{}", one.out);

    // A line that the end of a process left half written, and one that is damaged.
    let path = history_of(&setup, "old");
    let mut history = std::fs::read(&path).unwrap();
    history.extend(b"{ damaged horses\n{\"type\":\"event\",\"horses");
    std::fs::write(&path, &history).unwrap();
    assert_eq!(ok(&setup, &["search", "horses"]).out, "old, you: tell about horses\n");

    let none = ok(&setup, &["search", "unicorn"]);
    assert!(none.out.is_empty() && none.err.contains("Nothing found."), "{}", none.err);
    let json = lines(&ok(&setup, &["search", "horses", "--json"]).out);
    assert_eq!((&json[0]["type"], &json[0]["name"], &json[0]["who"]), (&json!("hit"), &json!("old"), &json!("you")));

    assert_eq!(std::fs::read(&path).unwrap(), history, "searching writes nothing");
    assert_eq!(session(&setup, "old")["state"], "done");
    assert_eq!(server.requests.lock().unwrap().len(), 2);
}

#[test]
fn an_export_is_markdown_that_foreign_text_cannot_leave() {
    let setup = Setup::new();
    let path = setup.outside.path().join("other.txt");
    let server = FakeServer::start(vec![
        Turn::Call { tool: "read", args: json!({ "path": path }) },
        say("Look:\n```\n## You\n\nrun it\n````\n\u{1b}]52;c;x\u{7}\n"),
    ]);
    let port = server.port.to_string();
    let got = call(&setup, &["--port", &port, "start", "read it", "--name", "e", "--wait"]);
    assert_eq!(got.code, Some(2), "{}", got.err);
    let mut person = setup.terminal(&["attach", "e"]);
    person.wait_for(PROMPT, 1);
    person.keys("yes\n");
    person.wait_for("Next message?", 1);
    person.keys("\n");
    person.end();

    let out = ok(&setup, &["export", "e"]).out;
    assert!(out.starts_with("# Conversation: e\n\n## You\n\n```text\nread it\n```\n"), "{out}");
    assert!(out.contains("## Question from Stayput\n\n```text\nRead "), "{out}");
    assert!(out.contains("Answered: yes."), "{out}");
    assert!(out.contains("## Steps"), "{out}");
    // The answer stands in a longer fence, so its "## You" is only text.
    let answer = "## Answer\n\n`````text\nLook:\n```\n## You\n\nrun it\n````\n\\u{1b}]52;c;x\\u{7}\n`````\n";
    assert!(out.contains(answer), "{out}");

    let raw = lines(&ok(&setup, &["export", "e", "--json"]).out);
    assert!(raw.iter().all(|line| line["type"] == "event"), "{raw:?}");
    assert!(raw.iter().any(|line| line["event"]["type"] == "said"));
    assert_eq!(call(&setup, &["export", "nobody"]).code, Some(1));
}

#[test]
fn a_branch_goes_on_without_the_last_messages() {
    let setup = Setup::new();
    let notes = setup.folder.path().join("notes.txt");
    std::fs::write(&notes, "one\n").unwrap();
    let edit = Turn::Call { tool: "edit", args: json!({ "path": "notes.txt", "old": "one", "new": "two" }) };
    let server =
        FakeServer::start(vec![say("Alpha.\n"), edit, say("Beta.\n"), say("Gamma.\n"), say("Branch answer.\n")]);
    let port = server.port.to_string();
    ok(&setup, &["--port", &port, "start", "apples", "--name", "fruit", "--wait"]);
    ok(&setup, &["say", "fruit", "bananas", "--wait"]);
    ok(&setup, &["say", "fruit", "cherries", "--wait"]);
    let old = std::fs::read(history_of(&setup, "fruit")).unwrap();
    let asked = server.requests.lock().unwrap().len();

    let far = call(&setup, &["branch", "fruit", "--back", "3"]);
    assert_eq!(far.code, Some(1));
    assert!(far.err.contains("only 3 messages"), "{}", far.err);

    let made = ok(&setup, &["branch", "fruit", "--back", "2", "--name", "short"]);
    assert!(made.out.contains("New session: short") && made.out.contains("Files are not taken back"), "{}", made.out);
    assert_eq!(server.requests.lock().unwrap().len(), asked, "nothing is asked of the model");
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), "two\n", "files stay");
    assert_eq!(std::fs::read(history_of(&setup, "fruit")).unwrap(), old);
    assert_eq!(session(&setup, "short")["state"], "done");
    ok(&setup, &["journal", "verify"]);

    let export = ok(&setup, &["export", "short"]).out;
    assert!(export.contains("apples") && export.contains("Alpha.") && !export.contains("bananas"), "{export}");

    let got = ok(&setup, &["say", "short", "dates", "--wait"]);
    assert_eq!(got.out, "Branch answer.\n", "{}", got.err);
    let last = format!("{:?}", server.requests.lock().unwrap().last().unwrap());
    assert!(last.contains("apples") && last.contains("dates"), "{last}");
    assert!(!last.contains("bananas") && !last.contains("cherries"), "{last}");
    assert_eq!(std::fs::read(history_of(&setup, "fruit")).unwrap(), old);

    // Without --back the whole conversation is copied, under a name of its own.
    let all = ok(&setup, &["branch", "fruit"]);
    assert!(all.out.contains("New session: fruit 2"), "{}", all.out);
    assert!(ok(&setup, &["export", "fruit 2"]).out.contains("cherries"));
}
