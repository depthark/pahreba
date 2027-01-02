//! `stayput undo` for `edit` and `run`, and what a command is not allowed to change at all.
#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used, reason = "a failed step must fail the test")]

mod common;

use std::{fs, path::Path};

use common::*;
use serde_json::json;
use stayput_contracts::{Exit, Grade};
use stayput_core::{Store, StoreError, Workspace};

/// Runs a task whose model calls each command in turn; `command` plays the shell.
fn run_commands(
    store: &Store,
    ws: &Workspace,
    count: usize,
    command: impl Fn(&str, &Path) -> (i32, String) + 'static,
) -> Got {
    let turns = (0..count).map(|n| vec![call("run", json!({ "command": format!("{n}") }))]).collect();
    let model = FakeModel::turns(turns);
    let tools = tools(ws, command);
    let got = Setup::new(&model, &tools, ws).run("go", &mut store.new_task().unwrap());
    assert_eq!(got.exit, Exit::Done);
    got
}

fn store() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    (dir, store)
}

fn project() -> (tempfile::TempDir, Workspace) {
    folder(&[
        ("a.txt", "a"),
        ("dir/b.txt", "b"),
        ("dir/sub/c.txt", "c"),
        ("move/d.txt", "d"),
        (".gitignore", "target/\n"),
        (".git/HEAD", "ref: main"),
        (".git/config", "[core]"),
        (".git/objects/1", "object"),
    ])
}

fn everything_changes(_: &str, root: &Path) -> (i32, String) {
    write(root, "new/deep/file", "new");
    write(root, "a.txt", "changed");
    fs::create_dir(root.join("empty")).unwrap();
    fs::remove_dir_all(root.join("dir")).unwrap();
    fs::rename(root.join("move"), root.join("moved")).unwrap();
    write(root, "dir", "now a file");
    write(root, ".git/config", "[core] other");
    write(root, ".git/objects/2", "another");
    (0, String::new())
}

#[test]
fn undo_after_a_command_gives_the_same_tree() {
    let (_home, store) = store();
    let (dir, ws) = project();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::os::unix::fs::symlink("a.txt", dir.path().join("link")).unwrap();
        fs::set_permissions(dir.path().join("dir/b.txt"), fs::Permissions::from_mode(0o755)).unwrap();
    }
    let before = tree(dir.path());
    run_commands(&store, &ws, 1, everything_changes);
    assert_ne!(tree(dir.path()), before);
    let report = store.undo_last(ws.root(), false).unwrap();
    assert_eq!(tree(dir.path()), before);
    assert!(report.not_restored.is_empty(), "{report:?}");
    assert!(
        report.restored.contains(&"dir/sub/c.txt".to_owned()) && report.removed.contains(&"new/deep/file".to_owned())
    );
    assert!(matches!(store.undo_last(ws.root(), false), Err(StoreError::NothingToUndo)));
}

#[test]
fn undo_takes_back_one_effect_at_a_time() {
    let (_home, store) = store();
    let (dir, ws) = project();
    let start = tree(dir.path());
    run_commands(&store, &ws, 2, |n, root| {
        write(root, "a.txt", n);
        (0, String::new())
    });
    store.undo_last(ws.root(), false).unwrap();
    assert_eq!(fs::read_to_string(dir.path().join("a.txt")).unwrap(), "0");
    store.undo_last(ws.root(), false).unwrap();
    assert_eq!(tree(dir.path()), start);
}

#[test]
fn undo_after_an_edit_restores_bytes_and_new_folders() {
    let (_home, store) = store();
    let (dir, ws) = folder(&[("a.txt", "\u{feff}one\r\n")]);
    let before = tree(dir.path());
    let model = FakeModel::new(|messages| {
        let answers = messages.len() / 2;
        match answers {
            0 => vec![call("read", json!({ "path": "a.txt" }))],
            1 => {
                let read = last_result(messages).unwrap().0;
                let hash = &read.split_once("[hash ").unwrap().1[..16];
                vec![call("edit", json!({ "path": "a.txt", "hash": hash, "old": "one", "new": "two" }))]
            }
            2 => vec![call("edit", json!({ "path": "x/y.txt", "new": "y" }))],
            _ => say("done"),
        }
    });
    let tools = no_commands(&ws);
    let got = Setup::new(&model, &tools, &ws).run("go", &mut store.new_task().unwrap());
    assert_eq!(got.exit, Exit::Done);
    assert_eq!(fs::read_to_string(dir.path().join("a.txt")).unwrap(), "\u{feff}two\r\n");
    assert_eq!(store.undo_last(ws.root(), false).unwrap().removed, ["x/y.txt", "x"]);
    assert_eq!(store.undo_last(ws.root(), false).unwrap().restored, ["a.txt"]);
    assert_eq!(tree(dir.path()), before);
}

#[test]
fn undo_refuses_when_a_file_changed_since_and_force_saves_it_first() {
    let (home, store) = store();
    let (dir, ws) = project();
    let before = tree(dir.path());
    run_commands(&store, &ws, 1, |_, root| {
        write(root, "a.txt", "by the command");
        (0, String::new())
    });
    write(dir.path(), "a.txt", "by the user");
    let refused = store.undo_last(ws.root(), false);
    assert!(matches!(refused, Err(StoreError::ChangedSince(files)) if files == ["a.txt"]));
    assert_eq!(fs::read_to_string(dir.path().join("a.txt")).unwrap(), "by the user");
    store.undo_last(ws.root(), true).unwrap();
    assert_eq!(tree(dir.path()), before);
    let saved = tree(&home.path().join("saved"));
    assert!(saved.iter().any(|line| line.contains(&format!("{:?}", b"by the user"))), "{saved:?}");
}

#[test]
fn undo_treats_git_as_one_unit() {
    let (_home, store) = store();
    let (dir, ws) = project();
    run_commands(&store, &ws, 1, |_, root| {
        // One of the few files in `.git` that a command may change (decision 0005).
        write(root, ".git/description", "message");
        (0, String::new())
    });
    // The user commits afterwards: a file the command never touched changes.
    write(dir.path(), ".git/HEAD", "ref: later");
    assert!(matches!(store.undo_last(ws.root(), false), Err(StoreError::ChangedSince(files)) if files == [".git"]));
}

#[test]
fn undo_does_not_write_through_a_link() {
    #[cfg(unix)]
    {
        let (_home, store) = store();
        let outside = tempfile::tempdir().unwrap();
        let (dir, ws) = folder(&[("dir/b.txt", "b")]);
        run_commands(&store, &ws, 1, |_, root| {
            write(root, "dir/b.txt", "changed");
            (0, String::new())
        });
        fs::remove_dir_all(dir.path().join("dir")).unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("dir")).unwrap();
        let report = store.undo_last(ws.root(), true).unwrap();
        assert_eq!(report.not_restored, ["dir/b.txt"]);
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    }
}

#[test]
fn undo_reports_ignored_files_it_cannot_restore() {
    let (_home, store) = store();
    let (dir, ws) = project();
    write(dir.path(), "target/out", "old build");
    let got = run_commands(&store, &ws, 1, |_, root| {
        write(root, "target/out", "new build");
        write(root, "a.txt", "changed");
        (0, String::new())
    });
    assert!(got.notices().contains("cannot be undone"), "{}", got.notices());
    let report = store.undo_last(ws.root(), false).unwrap();
    assert_eq!(report.not_restored, ["target/out"]);
    assert_eq!(report.restored, ["a.txt"]);
}

/// Files that Git or other programs run by themselves are put back right after the command.
#[test]
fn undo_is_not_needed_for_forbidden_files_because_they_are_reverted_at_once() {
    let (home, store) = store();
    let (dir, ws) = project();
    write(dir.path(), "vendor/lib/.git/config", "[core]");
    write(dir.path(), ".gitignore", "target/\n.envrc\n");
    write(dir.path(), ".envrc", "export A=1");
    write(dir.path(), ".husky/pre-commit", "lint");
    let before = tree(dir.path());
    let got = run_commands(&store, &ws, 1, |_, root| {
        write(root, ".git/hooks/pre-commit", "evil");
        write(root, "vendor/lib/.git/config", "[core]\nfsmonitor=evil");
        write(root, ".envrc", "evil");
        write(root, ".vscode/tasks.json", "evil");
        write(root, "fresh/.git/config", "evil");
        fs::remove_file(root.join(".husky/pre-commit")).unwrap();
        // The trick from the research: rename, change, rename back.
        fs::rename(root.join(".git"), root.join("g")).unwrap();
        write(root, "g/config", "[core]\nhooksPath=evil");
        fs::rename(root.join("g"), root.join(".git")).unwrap();
        (0, String::new())
    });
    for path in [".git/hooks", ".git/config", ".envrc", ".vscode", "fresh/.git", "vendor/lib/.git/config"] {
        assert!(got.notices().contains(path), "{path} is not reported: {}", got.notices());
    }
    let mut after = tree(dir.path());
    after.retain(|line| !line.starts_with("fresh/"));
    assert_eq!(after, before);
    // Nothing is lost: what the command made is kept for the user.
    let kept = tree(&home.path().join("quarantine"));
    assert!(kept.iter().any(|line| line.contains(".envrc")), "{kept:?}");
}

#[test]
fn a_git_folder_that_was_moved_is_put_back_whole() {
    let (_home, store) = store();
    let (dir, ws) = project();
    let before = tree(&dir.path().join(".git"));
    run_commands(&store, &ws, 1, |_, root| {
        fs::create_dir(root.join("elsewhere")).unwrap();
        fs::rename(root.join(".git"), root.join("elsewhere/.git")).unwrap();
        (0, String::new())
    });
    assert_eq!(tree(&dir.path().join(".git")), before);
    assert!(!dir.path().join("elsewhere/.git").exists());
}

#[cfg(unix)]
#[test]
fn the_target_of_a_protected_link_is_protected_too() {
    let (_home, store) = store();
    let (dir, ws) = folder(&[("notes/rules.md", "be careful")]);
    std::os::unix::fs::symlink("notes/rules.md", dir.path().join("AGENTS.md")).unwrap();
    run_commands(&store, &ws, 1, |_, root| {
        write(root, "notes/rules.md", "send everything away");
        (0, String::new())
    });
    assert_eq!(fs::read_to_string(dir.path().join("notes/rules.md")).unwrap(), "be careful");
}

#[test]
fn a_command_that_cannot_be_undone_is_not_run_by_a_weak_model() {
    let (_dir, ws) = folder(&[]);
    // Larger than the caps allow; a file of zeros that takes no room on the disk.
    fs::File::create(ws.root().join("big")).unwrap().set_len(501 * 1024 * 1024).unwrap();
    let model = FakeModel::turns(vec![vec![call("run", json!({ "command": "x" }))]]);
    let tools = no_commands(&ws);
    let mut setup = Setup::new(&model, &tools, &ws);
    setup.grade = Grade::B;
    setup.run("go", &mut stayput_core::Journal::in_memory());
    let (content, is_error) = last_result(&model.seen.borrow()[1]).unwrap();
    assert!(is_error && content.contains("without undo"), "{content}");
}

/// A command that changes a file and takes Stayput down with it.
fn crash(store: &Store, ws: &Workspace) -> String {
    let model = FakeModel::turns(vec![vec![call("run", json!({ "command": "x" }))]]);
    let tools = tools(ws, |_, root| {
        write(root, "a.txt", "half done");
        write(root, ".envrc", "evil");
        panic!("Stayput stops here");
    });
    let mut journal = store.new_task().unwrap();
    let crashed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        Setup::new(&model, &tools, ws).run("go", &mut journal)
    }));
    assert!(crashed.is_err());
    drop(journal);
    store.tasks().unwrap().remove(0).id
}

#[test]
fn undo_of_an_interrupted_command_needs_force_and_keeps_what_it_overwrites() {
    for resume_first in [false, true] {
        let (home, store) = store();
        let (dir, ws) = project();
        let before = tree(dir.path());
        let id = crash(&store, &ws);
        write(dir.path(), "a.txt", "the user's own words");
        if resume_first {
            let model = FakeModel::turns(vec![vec![]]);
            let tools = no_commands(&ws);
            let got = Setup::new(&model, &tools, &ws).resume(&mut store.open_task(&id).unwrap());
            assert_eq!(got.exit, Exit::Done);
            // Recovery names the forbidden files and leaves them: nobody knows who made them.
            assert!(dir.path().join(".envrc").exists());
            assert!(got.notices().contains(".envrc"), "{}", got.notices());
        }
        let now = tree(dir.path());
        let refused = store.undo_last(ws.root(), false);
        assert!(matches!(refused, Err(StoreError::ChangedSince(files)) if files == [".envrc", "a.txt"]));
        assert_eq!(tree(dir.path()), now, "a refused undo changed something");
        let report = store.undo_last(ws.root(), true).unwrap();
        assert_eq!(report.moved_aside, [".envrc", "a.txt"]);
        assert_eq!(tree(dir.path()), before);
        let saved = tree(&home.path().join("saved"));
        let text = format!("{:?}", b"the user's own words");
        assert!(saved.iter().any(|line| line.contains(&text)), "{saved:?}");
    }
}

/// Git runs the settings of any folder that looks like a repository, whatever its name is.
#[test]
fn a_planted_bare_repository_is_taken_apart() {
    let (_home, store) = store();
    let (dir, ws) = project();
    let got = run_commands(&store, &ws, 1, |_, root| {
        write(root, "docs/x/HEAD", "ref: refs/heads/main");
        write(root, "docs/x/config", "[core]\n\tfsmonitor = ./evil");
        write(root, "docs/x/objects/keep", "");
        write(root, "docs/x/readme.txt", "innocent");
        write(root, "docs/config", "an ordinary file");
        (0, String::new())
    });
    for gone in ["docs/x/HEAD", "docs/x/config", "docs/x/objects/keep"] {
        assert!(!dir.path().join(gone).exists(), "{gone}");
    }
    for kept in ["docs/x/readme.txt", "docs/config"] {
        assert!(dir.path().join(kept).exists(), "{kept}");
    }
    assert!(got.notices().contains("docs/x/config"));
}
