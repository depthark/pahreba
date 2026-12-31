//! A child process is killed at random points and started again until the task ends (criterion 7).
#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used, reason = "a failed step must fail the test")]
#![allow(clippy::print_stdout, reason = "the counts are printed")]

mod common;

use std::{
    env,
    fs::{self, OpenOptions},
    io::Write as _,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use common::*;
use pahreba_contracts::{Block, Exit, Label, Message, Record, Role};
use pahreba_core::{Journal, Store, StoreError, Workspace};
use serde_json::json;

const COMMANDS: [&str; 3] = ["one", "two", "three"];

fn script(messages: &[Message]) -> Vec<Block> {
    let run = |name: &str| vec![call("run", json!({ "command": name }))];
    match messages.iter().filter(|m| m.role == Role::Assistant).count() {
        0 => run("one"),
        1 => vec![call("read", json!({ "path": "a" }))],
        2 => {
            let read = last_result(messages).unwrap().0;
            let hash = &read.split_once("[hash ").unwrap().1[..16];
            vec![call("edit", json!({ "path": "a", "hash": hash, "old": "start\n", "new": "start\nedited\n" }))]
        }
        3 => run("two"),
        4 => vec![call("edit", json!({ "path": "b", "new": "b\n" }))],
        5 => run("three"),
        _ => say("done"),
    }
}

fn joined(journal: &Journal) -> Label {
    journal.entries().iter().fold(Label::USER, |label, entry| label.join(entry.label))
}

/// One life of `pahreba`: start the task, or continue it.
#[test]
#[ignore = "helper"]
fn child() {
    let Ok(folder) = env::var("PAHREBA_KILL") else { return };
    let folder = Path::new(&folder);
    let store = Store::open(&folder.join("home")).unwrap();
    let ws = Workspace::open(&folder.join("ws")).unwrap();
    let log = folder.join("log");
    let tools = tools(&ws, move |command, root| {
        // Outside the workspace: nothing can take this back.
        let mut file = OpenOptions::new().create(true).append(true).open(&log).unwrap();
        file.write_all(format!("{command}\n").as_bytes()).unwrap();
        thread::sleep(Duration::from_millis(3));
        fs::write(root.join(format!("made-by-{command}")), command).unwrap();
        (0, String::new())
    });
    let model = FakeModel::new(script);
    let setup = Setup::new(&model, &tools, &ws);
    let Some(task) = store.tasks().unwrap().pop() else {
        assert_eq!(setup.run("go", &mut store.new_task().unwrap()).exit, Exit::Done);
        return;
    };
    let mut journal = store.open_task(&task.id).unwrap();
    let (before, known) = (joined(&journal), journal.entries().len());
    if journal.entries().iter().any(|e| matches!(e.record, Record::TaskFinished { .. })) {
        return;
    }
    assert_eq!(setup.resume(&mut journal).exit, Exit::Done);
    // Labels after resume are the labels before.
    let first = &journal.entries()[known];
    if !matches!(first.record, Record::Result { .. }) {
        assert_eq!(first.label, before);
    }
    assert_eq!(joined(&journal), before.join(Label::FOREIGN));
}

fn spawn(folder: &Path) -> std::process::Child {
    Command::new(env::current_exe().unwrap())
        .args(["child", "--exact", "--ignored", "--nocapture"])
        .env("PAHREBA_KILL", folder)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

fn fresh() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    write(&dir.path().join("ws"), "a", "start\n");
    dir
}

/// What must hold once a task has ended, however often it was killed. Returns the unknown results.
fn check(folder: &Path, seed: u64) -> usize {
    let ws = folder.join("ws");
    let store = Store::open(&folder.join("home")).unwrap();
    store.verify(None).unwrap();
    let tasks = store.tasks().unwrap();
    assert_eq!(tasks.len(), 1, "seed {seed}");
    let journal = store.open_task(&tasks[0].id).unwrap();
    let records: Vec<&Record> = journal.entries().iter().map(|entry| &entry.record).collect();
    let results = records.iter().filter(|r| matches!(r, Record::Result { .. })).count();
    assert_eq!(results, 6, "seed {seed}: every call has one result");

    let log = fs::read_to_string(folder.join("log")).unwrap_or_default();
    let unknown = records.iter().filter(|r| matches!(r, Record::ResultUnknown { .. })).count();
    let mut missing = 0;
    for command in COMMANDS {
        let times = log.lines().filter(|line| *line == command).count();
        assert!(times <= 1, "seed {seed}: {command} ran {times} times");
        missing += usize::from(times == 0);
    }
    assert!(missing <= unknown, "seed {seed}: a command neither ran nor was reported");
    assert_eq!(fs::read_to_string(ws.join("a")).unwrap(), "start\nedited\n", "seed {seed}");
    assert_eq!(fs::read_to_string(ws.join("b")).unwrap(), "b\n", "seed {seed}");
    drop(journal);

    // Everything can still be taken back.
    loop {
        match store.undo_last(&ws, false) {
            // An interrupted command is only undone on request.
            Err(StoreError::ChangedSince(_)) if unknown > 0 => drop(store.undo_last(&ws, true).unwrap()),
            Ok(_) => {}
            Err(StoreError::NothingToUndo) => break,
            Err(error) => panic!("seed {seed}: {error}"),
        }
    }
    let left = tree(&ws);
    assert!(left.len() == 1 && left[0].starts_with("a "), "seed {seed}: {left:?}");
    assert_eq!(fs::read_to_string(ws.join("a")).unwrap(), "start\n", "seed {seed}");
    unknown
}

#[test]
#[ignore = "1,000 kills take minutes"]
fn kill_anywhere() {
    let seed = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos() as u64 | 1;
    let mut random = seed;
    let mut next = move || {
        // xorshift: enough to spread the kills.
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        random
    };

    let calm = fresh();
    let start = Instant::now();
    assert!(spawn(calm.path()).wait().unwrap().success());
    let mut whole = start.elapsed().as_micros() as u64;
    check(calm.path(), seed);

    let (mut kills, mut tasks, mut unknown) = (0, 0, 0);
    while kills < 1000 {
        let dir = fresh();
        // The window grows within a task, so that every task ends however busy the machine is.
        let mut window = whole;
        let before = kills;
        loop {
            window += window / 16;
            let mut child = spawn(dir.path());
            thread::sleep(Duration::from_micros(next() % window));
            let _ = child.kill();
            let output = child.wait_with_output().unwrap();
            if output.status.success() {
                break;
            }
            let errors = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.code().is_none(), "seed {seed}: the child failed: {errors}");
            kills += 1;
        }
        // And it follows the speed of the machine, aiming at a few kills for each task.
        match kills - before {
            0..=2 => whole -= whole / 10,
            8.. => whole += whole / 10,
            _ => {}
        }
        unknown += check(dir.path(), seed);
        tasks += 1;
        if tasks % 20 == 0 {
            println!("{kills} kills, {tasks} tasks, {:?} so far", start.elapsed());
        }
    }
    println!(
        "seed {seed}: {kills} kills over {tasks} tasks, {unknown} results reported unknown, one run takes {whole} us"
    );
}
