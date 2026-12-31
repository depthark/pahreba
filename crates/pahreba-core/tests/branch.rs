//! A branch of a conversation: what it keeps and what it must not.
#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used, reason = "a failed step must fail the test")]

mod common;

use common::*;
use pahreba_contracts::{Answer, Block, Exit, Message, Record, Role};
use pahreba_core::{Store, StoreError};
use serde_json::json;

fn texts(messages: &[Message]) -> String {
    format!("{messages:?}")
}

fn answers(messages: &[Message]) -> usize {
    messages.iter().filter(|message| message.role == Role::Assistant).count()
}

#[test]
fn a_branch_keeps_the_labels_and_leaves_out_what_came_after() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    let (_project, ws) = folder(&[("a.txt", "foreign words")]);
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("o.txt"), "out").unwrap();
    // Its long name, as in `agent.rs`.
    let path = outside.path().join("o.txt").canonicalize().unwrap();
    let model = FakeModel::new(move |messages| {
        let last = texts(std::slice::from_ref(messages.last().unwrap()));
        if last.contains("first") {
            vec![call("read", json!({ "path": "a.txt" }))]
        } else if last.contains("outside") {
            vec![call("read", json!({ "path": path }))]
        } else {
            say("fine")
        }
    });
    let tools = no_commands(&ws);
    let setup = Setup::new(&model, &tools, &ws);
    let mut journal = store.new_task().unwrap();
    let old = journal.task_id().unwrap().to_owned();
    assert_eq!(setup.run("first", &mut journal).exit, Exit::Done);
    assert_eq!(setup.go_on("second", &mut journal).exit, Exit::Done);
    drop(journal);
    assert_eq!(store.user_messages(&old).unwrap(), ["first", "second"]);
    let before: Vec<String> = store.open_task(&old).unwrap().entries().iter().map(|e| format!("{e:?}")).collect();

    let new = store.branch_task(&old, 1).unwrap();
    assert_ne!(new, old);
    store.verify(None).unwrap();
    assert_eq!(store.user_messages(&new).unwrap(), ["first"]);
    let after: Vec<String> = store.open_task(&old).unwrap().entries().iter().map(|e| format!("{e:?}")).collect();
    assert_eq!(before, after, "the old task stays as it is");

    // What was read before the cut still counts.
    let mut copy = store.open_task(&new).unwrap();
    let got = setup.go_on("read outside", &mut copy);
    assert_eq!(got.exit, Exit::AwaitingApproval);
    assert!(got.asked[0].tainted, "{:?}", got.asked);
    let seen = texts(model.seen.borrow().last().unwrap());
    assert!(seen.contains("foreign words") && !seen.contains("second"), "{seen}");
}

#[test]
fn a_branch_holds_no_approval_runs_no_command_again_and_takes_no_change_back() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    let (project, ws) = folder(&[("a.txt", "one")]);
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("o.txt"), "out").unwrap();
    let path = outside.path().join("o.txt").canonicalize().unwrap();
    let model = FakeModel::new(move |messages| match answers(messages) {
        0 => vec![call("edit", json!({ "path": "a.txt", "old": "one", "new": "two" }))],
        1 => vec![call("run", json!({ "command": "make" }))],
        2 => vec![call("read", json!({ "path": path }))],
        _ => say("done"),
    });
    let ran = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = std::rc::Rc::clone(&ran);
    let tools = tools(&ws, move |_, _| {
        count.set(count.get() + 1);
        (0, String::new())
    });
    let mut setup = Setup::new(&model, &tools, &ws);
    setup.answer = Answer::Approved;
    let mut journal = store.new_task().unwrap();
    let old = journal.task_id().unwrap().to_owned();
    assert_eq!(setup.run("go", &mut journal).exit, Exit::Done);
    drop(journal);
    assert_eq!(ran.get(), 1);

    let new = store.branch_task(&old, 1).unwrap();
    store.verify(None).unwrap();
    let copy = store.open_task(&new).unwrap();
    let approval = |record: &Record| matches!(record, Record::Asked { .. } | Record::Answered { .. });
    assert!(!copy.entries().iter().any(|entry| approval(&entry.record)));
    drop(copy);
    assert_eq!(ran.get(), 1);

    // The one change of the folder can be taken back once, not once more through the copy.
    store.undo_last(ws.root(), false).unwrap();
    assert_eq!(std::fs::read_to_string(project.path().join("a.txt")).unwrap(), "one");
    assert!(matches!(store.undo_last(ws.root(), false), Err(StoreError::NothingToUndo)));
}

#[test]
fn a_call_without_a_result_is_not_copied() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    let (_project, ws) = folder(&[]);
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("o.txt"), "out").unwrap();
    let path = outside.path().join("o.txt").canonicalize().unwrap();
    let model = FakeModel::turns(vec![vec![call("read", json!({ "path": path }))]]);
    let tools = no_commands(&ws);
    let setup = Setup::new(&model, &tools, &ws);
    let mut journal = store.new_task().unwrap();
    let old = journal.task_id().unwrap().to_owned();
    assert_eq!(setup.run("go", &mut journal).exit, Exit::AwaitingApproval);
    drop(journal);

    let new = store.branch_task(&old, 1).unwrap();
    let copy = store.open_task(&new).unwrap();
    let asks = |record: &Record| match record {
        Record::ModelAnswer { completion } => completion.blocks.iter().any(|b| matches!(b, Block::ToolCall { .. })),
        _ => false,
    };
    assert!(!copy.entries().iter().any(|entry| asks(&entry.record)), "{:?}", copy.entries());
}
