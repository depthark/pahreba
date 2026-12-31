//! Findings of the wave 3 code review (docs/crisp/0.1/3-review.md), kept as tests of the fixes.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used, reason = "a failed step must fail the test")]

mod common;

use std::{
    fs,
    os::unix::fs::{PermissionsExt as _, symlink},
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    process::Command,
};

use common::*;
use pahreba_contracts::{Answer, Exit};
use pahreba_core::{Journal, Store, StoreError, Tool, Workspace};
use serde_json::{Value, json};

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
fn a_refused_undo_of_an_interrupted_command_changes_nothing() {
    let (_dir, ws) = folder(&[(".vscode/settings.json", "old"), ("code.txt", "v1")]);
    let tools = tools(&ws, |_, root| {
        write(root, "code.txt", "by the command");
        panic!("pahreba dies here")
    });
    let (_store, store) = store();
    let died = catch_unwind(AssertUnwindSafe(|| {
        one_call(&ws, &tools, &mut store.new_task().unwrap(), "run", json!({ "command": "x" }));
    }));
    assert!(died.is_err());
    // The user works on.
    write(ws.root(), ".vscode/settings.json", "mine");
    write(ws.root(), ".envrc", "mine");
    assert!(store.undo_last(ws.root(), false).is_err());
    assert_eq!(fs::read_to_string(ws.root().join(".vscode/settings.json")).unwrap(), "mine");
    assert!(ws.root().join(".envrc").exists(), "the user's .envrc was moved away");
}

#[test]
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
    let report = store.undo_last(ws.root(), false).unwrap();
    assert!(report.not_restored.contains(&"data.db".to_owned()), "{report:?}");
}

#[test]
fn a_secret_name_that_is_a_link_stays_secret() {
    let (_dir, ws) = folder(&[("config/local", "STRIPE=correct horse battery staple\n")]);
    symlink("config/local", ws.root().join(".env")).unwrap();
    let tools = no_commands(&ws);
    let (_, seen) = one_call(&ws, &tools, &mut Journal::in_memory(), "read", json!({ "path": ".env" }));
    assert!(!seen.contains("correct horse"), "{seen}");
}

#[test]
fn an_edit_under_a_linked_vscode_folder_needs_approval() {
    let (_dir, ws) = folder(&[("conf/keep", "")]);
    symlink("conf", ws.root().join(".vscode")).unwrap();
    let tools = no_commands(&ws);
    let args = json!({ "path": ".vscode/tasks.json", "new": "{}" });
    let (got, _) = one_call(&ws, &tools, &mut Journal::in_memory(), "edit", args);
    assert_eq!(got.asked.len(), 1, "written without a question");
}

#[test]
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
    let _ = store.undo_last(ws.root(), true);
    assert_eq!(fs::read_to_string(ws.root().join("ro/f.txt")).unwrap(), "alpha\nmy own line\n");
}

/// A path longer than the system takes cannot be named, so its folder goes with it.
#[test]
fn a_path_that_is_too_long_does_not_keep_forbidden_files() {
    let (_dir, ws) = folder(&[("src/kept.rs", "old")]);
    let tools = tools(&ws, |_, root| {
        write(root, ".envrc", "planted");
        let deeper = "i=0; while [ $i -lt $1 ]; do mkdir $0 && cd -P $0; i=$((i+1)); done; echo x > deep";
        let name = "d".repeat(100);
        // macOS takes 1024 bytes, Linux 4096.
        let folders = if cfg!(target_os = "macos") { "14" } else { "45" };
        let made = Command::new("/bin/sh").args(["-c", deeper, &name, folders]).current_dir(root.join("src")).status();
        assert!(made.unwrap().success());
        (0, String::new())
    });
    let (home, store) = store();
    let (got, _) = one_call(&ws, &tools, &mut store.new_task().unwrap(), "run", json!({ "command": "x" }));
    assert!(!ws.root().join(".envrc").exists(), "{}", got.notices());
    assert!(!ws.root().join("src").join("d".repeat(100)).exists(), "{}", got.notices());
    assert!(ws.root().join("src/kept.rs").exists());
    assert!(home.path().join("quarantine").exists());
    // The next command can be saved again.
    let tools = no_commands(&ws);
    let edit = json!({ "path": "src/kept.rs", "old": "old", "new": "new" });
    one_call(&ws, &tools, &mut store.new_task().unwrap(), "edit", edit);
    assert_eq!(store.undo_last(ws.root(), false).unwrap().restored, ["src/kept.rs"]);
}

#[cfg(target_os = "macos")]
#[test]
fn a_locked_file_does_not_stay() {
    let (_dir, ws) = folder(&[(".husky/pre-commit", "lint")]);
    let tools = tools(&ws, |_, root| {
        write(root, ".envrc", "planted");
        write(root, ".husky/pre-commit", "planted");
        let locked = [".envrc", ".husky/pre-commit", ".husky"].map(|path| root.join(path));
        assert!(Command::new("/usr/bin/chflags").arg("uchg").args(locked).status().unwrap().success());
        (0, String::new())
    });
    let (home, store) = store();
    let (got, _) = one_call(&ws, &tools, &mut store.new_task().unwrap(), "run", json!({ "command": "x" }));
    // Nothing locked may stay behind, or the test folders cannot be removed.
    for folder in [ws.root(), home.path()] {
        Command::new("/usr/bin/chflags").args(["-R", "nouchg"]).arg(folder).status().unwrap();
    }
    assert!(!ws.root().join(".envrc").exists(), "{}", got.notices());
    assert_eq!(fs::read_to_string(ws.root().join(".husky/pre-commit")).unwrap(), "lint");
}

#[test]
fn resume_after_a_kill_names_the_files_and_touches_nothing() {
    let (_dir, ws) = folder(&[(".git/HEAD", "ref: refs/heads/main"), ("code.txt", "v1")]);
    let dies = tools(&ws, |_, _| panic!("pahreba dies here"));
    let (_store, store) = store();
    let died = catch_unwind(AssertUnwindSafe(|| {
        one_call(&ws, &dies, &mut store.new_task().unwrap(), "run", json!({ "command": "x" }));
    }));
    assert!(died.is_err());
    // The user commits and works on.
    write(ws.root(), ".git/HEAD", "ref: refs/heads/mine");
    write(ws.root(), ".envrc", "mine");
    let before = tree(ws.root());
    let id = store.tasks().unwrap().remove(0).id;
    let model = FakeModel::turns(vec![vec![]]);
    let tools = no_commands(&ws);
    let got = Setup::new(&model, &tools, &ws).resume(&mut store.open_task(&id).unwrap());
    assert_eq!(got.exit, Exit::Done);
    assert!(got.notices().contains("not taken back") && got.notices().contains(".envrc"), "{}", got.notices());
    assert_eq!(tree(ws.root()), before);
    assert!(store.undo_last(ws.root(), false).is_err());
    assert_eq!(tree(ws.root()), before);
    // With force the user's git files still stay.
    let report = store.undo_last(ws.root(), true).unwrap();
    assert!(report.left_alone.contains(&".git/HEAD".to_owned()), "{report:?}");
    assert!(report.moved_aside.contains(&".envrc".to_owned()) && report.kept_in.is_some(), "{report:?}");
    assert_eq!(fs::read_to_string(ws.root().join(".git/HEAD")).unwrap(), "ref: refs/heads/mine");
}

#[test]
fn undo_stays_in_its_folder() {
    let (_dir, ws) = folder(&[("notes.txt", "alpha")]);
    let (_other, other) = folder(&[]);
    let tools = no_commands(&ws);
    let (_store, store) = store();
    let edit = json!({ "path": "notes.txt", "old": "alpha", "new": "beta" });
    one_call(&ws, &tools, &mut store.new_task().unwrap(), "edit", edit);
    assert!(matches!(store.undo_last(other.root(), false), Err(StoreError::NothingToUndo)));
    assert_eq!(fs::read_to_string(ws.root().join("notes.txt")).unwrap(), "beta");
}

#[test]
fn the_target_of_a_secret_link_is_secret_under_its_own_name_too() {
    let (_dir, ws) = folder(&[("config/local", "STRIPE=correct horse battery staple\n")]);
    symlink("config/local", ws.root().join(".env")).unwrap();
    let tools = no_commands(&ws);
    for (tool, args) in [
        ("read", json!({ "path": "config/local" })),
        ("search", json!({ "text": "STRIPE" })),
        ("search", json!({ "text": "STRIPE", "path": "config" })),
        ("edit", json!({ "path": "config/local", "old": "STRIPE", "new": "X" })),
    ] {
        let (_, seen) = one_call(&ws, &tools, &mut Journal::in_memory(), tool, args);
        assert!(!seen.contains("correct horse"), "{tool}: {seen}");
    }
    assert!(fs::read_to_string(ws.root().join("config/local")).unwrap().starts_with("STRIPE="));
}

#[test]
fn the_model_is_told_why_a_call_with_a_secret_is_not_made() {
    let (_dir, ws) = folder(&[]);
    let tools = no_commands(&ws);
    let args = json!({ "path": "settings.py", "new": "DB_PASSWORD = \"Summer2024!\"\n" });
    let (_, seen) = one_call(&ws, &tools, &mut Journal::in_memory(), "edit", args);
    assert!(seen.contains("looks like a secret") && !seen.contains("Summer2024"), "{seen}");
    assert!(!ws.root().join("settings.py").exists());
}

#[test]
fn ignored_files_are_announced_once_before_the_first_command() {
    let (_dir, ws) = folder(&[(".gitignore", "*.db\n"), ("data.db", "precious")]);
    let tools = tools(&ws, |_, _| (0, String::new()));
    let turns = ["a", "b"].map(|command| vec![call("run", json!({ "command": command }))]);
    let model = FakeModel::turns(turns.to_vec());
    let got = Setup::new(&model, &tools, &ws).run("go", &mut Journal::in_memory());
    assert_eq!(got.notices().matches("files that git ignores").count(), 1, "{}", got.notices());
}

/// Two `pahreba approve` at once: the approved command runs once.
#[test]
fn a_task_continued_twice_at_once_runs_its_command_once() {
    for _ in 0..20 {
        let (dir, ws) = folder(&[]);
        let (_store, store) = store();
        let asks = json!({ "command": "x", "hosts": ["example.com"] });
        let model = FakeModel::turns(vec![vec![call("run", asks)]]);
        let tools = no_commands(&ws);
        let mut setup = Setup::new(&model, &tools, &ws);
        setup.answer = Answer::Unavailable;
        assert_eq!(setup.run("go", &mut store.new_task().unwrap()).exit, Exit::AwaitingApproval);
        let id = store.tasks().unwrap().remove(0).id;
        let start = std::sync::Barrier::new(2);
        let approve = || {
            let ws = Workspace::open(dir.path()).unwrap();
            let tools = tools_of(&ws);
            let model = FakeModel::turns(vec![vec![]]);
            start.wait();
            // Tried until the other one lets go, so that it lands right after the other's work.
            let mut journal = loop {
                if let Ok(journal) = store.open_task(&id) {
                    break journal;
                }
            };
            let mut setup = Setup::new(&model, &tools, &ws);
            setup.answer = Answer::Approved;
            setup.resume(&mut journal);
        };
        std::thread::scope(|scope| {
            scope.spawn(approve);
            scope.spawn(approve);
        });
        assert_eq!(fs::read_to_string(dir.path().join("runs")).unwrap_or_default(), "x");
    }
}

fn tools_of(ws: &Workspace) -> Vec<Box<dyn Tool>> {
    tools(ws, |_, root| {
        let runs = fs::read_to_string(root.join("runs")).unwrap_or_default();
        write(root, "runs", &format!("{runs}x"));
        (0, String::new())
    })
}
