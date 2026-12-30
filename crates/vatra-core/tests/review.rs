//! Findings of the wave 3 code review (docs/crisp/0.1/3-review.md). Each test states what should
//! hold and fails today, so it is ignored. Remove the `ignore` together with the fix:
//! `cargo test -p vatra-core --test review -- --ignored`
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used, reason = "a failed step must fail the test")]

mod common;

use std::{
    fs,
    os::unix::fs::{PermissionsExt as _, symlink},
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
};

use common::*;
use serde_json::{Value, json};
use vatra_contracts::Answer;
use vatra_core::{Journal, Store, Tool, Workspace};

fn store() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    (dir, store)
}

/// One task in which the model makes one call. Returns the conversation of the last request.
fn one_call(ws: &Workspace, tools: &[Box<dyn Tool>], journal: &mut Journal, tool: &str, args: Value) -> (Got, String) {
    let model = FakeModel::turns(vec![vec![call(tool, args)]]);
    let got = Setup::new(&model, tools, ws).run("go", journal);
    let seen = format!("{:?}", model.seen.borrow().last());
    (got, seen)
}

fn mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
#[ignore = "review finding 1: one I/O error switches the protection after a command off"]
fn forbidden_files_are_reverted_even_when_one_of_them_cannot_be_moved() {
    let (_dir, ws) = folder(&[(".vscode/settings.json", "{}")]);
    let tools = tools(&ws, |_, root| {
        write(root, ".envrc", "planted");
        write(root, ".vscode/tasks.json", "planted");
        mode(&root.join(".vscode"), 0o500);
        (0, String::new())
    });
    let (_store, store) = store();
    one_call(&ws, &tools, &mut store.new_task().unwrap(), "run", json!({ "command": "x" }));
    mode(&ws.root().join(".vscode"), 0o700);
    assert!(!ws.root().join(".vscode/tasks.json").exists(), "tasks.json stayed");
    assert!(!ws.root().join(".envrc").exists(), ".envrc stayed");
}

#[test]
#[ignore = "review finding 2: undo moves the user's files and then says that nothing was undone"]
fn a_refused_undo_of_an_interrupted_command_changes_nothing() {
    let (_dir, ws) = folder(&[(".vscode/settings.json", "old"), ("code.txt", "v1")]);
    let tools = tools(&ws, |_, root| {
        write(root, "code.txt", "by the command");
        panic!("vatra dies here")
    });
    let (_store, store) = store();
    let died = catch_unwind(AssertUnwindSafe(|| {
        one_call(&ws, &tools, &mut store.new_task().unwrap(), "run", json!({ "command": "x" }));
    }));
    assert!(died.is_err());
    // The user works on.
    write(ws.root(), ".vscode/settings.json", "mine");
    write(ws.root(), ".envrc", "mine");
    assert!(store.undo_last(false).is_err());
    assert_eq!(fs::read_to_string(ws.root().join(".vscode/settings.json")).unwrap(), "mine");
    assert!(ws.root().join(".envrc").exists(), "the user's .envrc was moved away");
}

#[test]
#[ignore = "review finding 3: undo skips the newest command without a word"]
fn undo_does_not_silently_take_back_an_older_effect() {
    let (_dir, ws) = folder(&[("notes.txt", "alpha"), (".gitignore", "*.db\n"), ("data.db", "precious")]);
    let tools = tools(&ws, |_, root| {
        write(root, "data.db", "wiped");
        (0, String::new())
    });
    let (_store, store) = store();
    let edit = json!({ "path": "notes.txt", "old": "alpha", "new": "beta" });
    one_call(&ws, &tools, &mut store.new_task().unwrap(), "edit", edit);
    one_call(&ws, &tools, &mut store.new_task().unwrap(), "run", json!({ "command": "x" }));
    let report = store.undo_last(false).unwrap();
    assert!(report.not_restored.contains(&"data.db".to_owned()), "{report:?}");
}

#[test]
#[ignore = "review finding 4: a linked .env is read as an ordinary file"]
fn a_secret_name_that_is_a_link_stays_secret() {
    let (_dir, ws) = folder(&[("config/local", "STRIPE=correct horse battery staple\n")]);
    symlink("config/local", ws.root().join(".env")).unwrap();
    let tools = no_commands(&ws);
    let (_, seen) = one_call(&ws, &tools, &mut Journal::in_memory(), "read", json!({ "path": ".env" }));
    assert!(!seen.contains("correct horse"), "{seen}");
}

#[test]
#[ignore = "review finding 6: an edit through a linked folder skips the approval"]
fn an_edit_under_a_linked_vscode_folder_needs_approval() {
    let (_dir, ws) = folder(&[("conf/keep", "")]);
    symlink("conf", ws.root().join(".vscode")).unwrap();
    let tools = no_commands(&ws);
    let args = json!({ "path": ".vscode/tasks.json", "new": "{}" });
    let (got, _) = one_call(&ws, &tools, &mut Journal::in_memory(), "edit", args);
    assert_eq!(got.asked.len(), 1, "written without a question");
}

#[test]
#[ignore = "review finding 5: the secret filter changes what is written to disk"]
fn a_file_is_written_as_the_model_wrote_it_or_not_at_all() {
    let (_dir, ws) = folder(&[]);
    let tools = no_commands(&ws);
    let content = "DB_PASSWORD = \"Summer2024!\"\n";
    let args = json!({ "path": "settings.py", "new": content });
    one_call(&ws, &tools, &mut Journal::in_memory(), "edit", args);
    let written = fs::read_to_string(ws.root().join("settings.py")).ok();
    assert!(written.as_deref().is_none_or(|text| text == content), "{written:?}");
}

#[test]
#[ignore = "review finding 7: an edit that failed is still undone"]
fn undo_leaves_the_file_of_a_failed_edit_alone() {
    let (_dir, ws) = folder(&[("ro/f.txt", "alpha\n")]);
    mode(&ws.root().join("ro"), 0o500);
    let tools = no_commands(&ws);
    let (_store, store) = store();
    let edit = json!({ "path": "ro/f.txt", "old": "alpha", "new": "beta" });
    let mut setup_journal = store.new_task().unwrap();
    let model = FakeModel::turns(vec![vec![call("edit", edit)]]);
    let mut setup = Setup::new(&model, &tools, &ws);
    setup.answer = Answer::Approved;
    setup.run("go", &mut setup_journal);
    drop(setup_journal);
    mode(&ws.root().join("ro"), 0o700);
    write(ws.root(), "ro/f.txt", "alpha\nmy own line\n");
    let _ = store.undo_last(true);
    assert_eq!(fs::read_to_string(ws.root().join("ro/f.txt")).unwrap(), "alpha\nmy own line\n");
}
