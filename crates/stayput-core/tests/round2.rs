//! Findings 1, 2, 3, 4 of the second review (docs/crisp/0.1/4-review.md), kept as tests of the fixes.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used, reason = "a failed step must fail the test")]

mod common;

use std::{
    fs,
    os::unix::fs::{PermissionsExt as _, symlink},
    path::Path,
    sync::mpsc,
    time::Duration,
};

use common::*;
use serde_json::json;
use stayput_contracts::{Answer, Exit};
use stayput_core::{Journal, Store, StoreError, Workspace};
use stayput_guard::StopFlag;

fn store() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    (dir, store)
}

/// One approved command, with the flag that stops the task.
fn run_one(journal: &mut Journal, ws: &Workspace, command: impl Fn(&Path, &StopFlag) + 'static) -> Got {
    let model = FakeModel::turns(vec![vec![call("run", json!({ "command": "x" }))]]);
    let stop = StopFlag::default();
    let flag = stop.clone();
    let tools = tools(ws, move |_, root| {
        command(root, &flag);
        (0, String::new())
    });
    let mut setup = Setup::new(&model, &tools, ws);
    setup.answer = Answer::Approved;
    setup.stop = stop;
    setup.run("go", journal)
}

fn text(root: &Path, path: &str) -> String {
    fs::read_to_string(root.join(path)).unwrap_or_default()
}

fn mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// Ten bytes on disk that would take hours to read.
fn sparse(path: &Path) {
    fs::File::create(path).unwrap().set_len(1 << 40).unwrap();
}

/// Fails instead of hanging for hours.
fn within_a_minute<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let (done, result) = mpsc::channel();
    std::thread::spawn(move || done.send(work()));
    result.recv_timeout(Duration::from_secs(60)).expect("the check did not end in a minute")
}

/// A name so long that nothing can be added to it, so it cannot be renamed, and a file where the
/// quarantine should be, so it cannot be moved either. A full disk does both.
#[test]
fn a_forbidden_file_that_cannot_be_moved_or_renamed_is_removed() {
    let (home, store) = store();
    let long = format!(".vscode/{}", "n".repeat(250));
    let changed = format!(".husky/{}", "m".repeat(250));
    let (dir, ws) = folder(&[(&changed, "lint"), (".vscode/keep", "")]);
    fs::write(home.path().join("quarantine"), "in the way").unwrap();
    let (new, old) = (long.clone(), changed.clone());
    let got = run_one(&mut store.new_task().unwrap(), &ws, move |root, _| {
        write(root, &new, "planted");
        write(root, &old, "planted");
    });
    assert!(!dir.path().join(&long).exists(), "the planted file stayed\n{}", got.notices());
    assert_eq!(text(dir.path(), &changed), "lint", "{}", got.notices());
    assert!(got.notices().contains("(not kept, it could not be moved)"), "{}", got.notices());
    assert!(!got.notices().contains("are kept in"), "nothing was kept\n{}", got.notices());
    assert_eq!(got.exit, Exit::Done);
}

/// What could not be put back after the command, as on a full disk, `undo` puts back later.
#[test]
fn what_could_not_be_put_back_is_restored_by_undo() {
    let (home, store) = store();
    let (dir, ws) = folder(&[(".envrc", "safe")]);
    let blobs = home.path().canonicalize().unwrap().join("blobs");
    let (saved, away) = (blobs.clone(), blobs.with_extension("away"));
    let hidden = away.clone();
    let got = run_one(&mut store.new_task().unwrap(), &ws, move |root, _| {
        fs::remove_file(root.join(".envrc")).unwrap();
        fs::rename(&saved, &hidden).unwrap();
    });
    assert_eq!(got.exit, Exit::Error, "{}", got.notices());
    fs::rename(away, blobs).unwrap();
    store.undo_last(ws.root(), false).unwrap();
    assert_eq!(text(dir.path(), ".envrc"), "safe");
}

#[test]
fn new_and_grown_forbidden_files_are_taken_back_without_reading_them() {
    within_a_minute(|| {
        let (_home, store) = store();
        let (dir, ws) = folder(&[(".envrc", "safe"), (".vscode/settings.json", "{}")]);
        let got = run_one(&mut store.new_task().unwrap(), &ws, |root, _| {
            write(root, ".envrc", "planted");
            sparse(&root.join(".vscode/big"));
            sparse(&root.join(".vscode/settings.json"));
        });
        assert_eq!(text(dir.path(), ".envrc"), "safe", "{}", got.notices());
        assert_eq!(text(dir.path(), ".vscode/settings.json"), "{}", "{}", got.notices());
        assert!(!dir.path().join(".vscode/big").exists(), "{}", got.notices());
    });
}

#[test]
fn a_stop_ends_the_reading_after_everything_forbidden_is_back() {
    within_a_minute(|| {
        let (_home, store) = store();
        let (dir, ws) = folder(&[(".envrc", "safe")]);
        let got = run_one(&mut store.new_task().unwrap(), &ws, |root, stop| {
            write(root, ".envrc", "evil");
            sparse(&root.join("big.bin"));
            stop.stop();
        });
        assert_eq!(text(dir.path(), ".envrc"), "safe", "{}", got.notices());
        assert_eq!(got.exit, Exit::Interrupted);
    });
}

#[test]
fn undo_is_unsure_about_a_command_whose_check_was_stopped() {
    let (_home, store) = store();
    let (dir, ws) = folder(&[("a.txt", "a")]);
    run_one(&mut store.new_task().unwrap(), &ws, |root, stop| {
        write(root, "a.txt", "changed");
        stop.stop();
    });
    let refused = store.undo_last(ws.root(), false);
    assert!(matches!(refused, Err(StoreError::ChangedSince(ref files)) if files == &["a.txt"]), "{refused:?}");
    store.undo_last(ws.root(), true).unwrap();
    assert_eq!(text(dir.path(), "a.txt"), "a");
}

const PACK: &str = ".git/objects/pack/pack-1.pack";

/// A project too large for undo, so git objects have no saved copy.
fn large_project() -> (tempfile::TempDir, Workspace) {
    let (dir, ws) = folder(&[(PACK, "the history of the project"), (".git/HEAD", "ref: refs/heads/main\n")]);
    // Over the size limit for undo, without using the disk.
    fs::File::create(ws.root().join("big.bin")).unwrap().set_len(600 << 20).unwrap();
    (dir, ws)
}

/// Git itself gives a pack a new time stamp when it writes an object that exists.
#[test]
fn a_pack_with_a_new_time_stamp_stays_in_the_repository() {
    let (_dir, ws) = large_project();
    let got = run_one(&mut Journal::in_memory(), &ws, |root, _| {
        let file = fs::File::options().write(true).open(root.join(PACK)).unwrap();
        file.set_modified(std::time::SystemTime::now()).unwrap();
    });
    assert!(ws.root().join(PACK).exists(), "the pack was taken out of the repository\n{}", got.notices());
    assert!(!got.notices().contains("pack-1"), "{}", got.notices());
}

#[test]
fn an_object_without_a_saved_copy_is_named_and_not_touched() {
    let (_dir, ws) = large_project();
    let (_home, store) = store();
    let got = run_one(&mut store.new_task().unwrap(), &ws, |root, _| mode(&root.join(PACK), 0o755));
    assert_eq!(text(ws.root(), PACK), "the history of the project", "{}", got.notices());
    assert!(got.notices().contains("not taken back") && got.notices().contains("pack-1"), "{}", got.notices());
    assert_eq!(got.exit, Exit::Error);
}

fn repository() -> (tempfile::TempDir, Workspace) {
    folder(&[
        ("a.txt", "one"),
        (".git/HEAD", "ref: refs/heads/main\n"),
        (".git/config", "[core]"),
        (".git/index", "index one"),
        (".git/refs/heads/main", "1111"),
        (".git/logs/HEAD", "log one"),
        (".git/objects/aa/11", "object"),
        (".git/info/exclude", ""),
        (".git/MERGE_HEAD", "2222"),
        (".git/worktrees/w/HEAD", "ref: refs/heads/w"),
        (".git/worktrees/w/gitdir", "/somewhere"),
        (".git/modules/lib/HEAD", "ref: refs/heads/main"),
        (".git/modules/lib/config", "[core]"),
        (".git/modules/deep/lib/HEAD", "ref: refs/heads/main"),
    ])
}

/// The sandbox keeps commands out of `.git`, so this is the person at work.
#[test]
fn a_commit_of_the_person_during_a_command_stays() {
    let (_dir, ws) = repository();
    let (_home, store) = store();
    let written = [
        (".git/HEAD", "ref: refs/heads/topic\n"),
        (".git/index", "index two"),
        (".git/index.lock", "half"),
        (".git/refs/heads/main", "3333"),
        (".git/refs/heads/feature/x", "4444"),
        (".git/refs/heads/main.lock", "5555"),
        (".git/logs/HEAD", "log two"),
        (".git/logs/refs/heads/feature/x", "log"),
        (".git/objects/bb/22", "new object"),
        (".git/objects/pack/pack-2.idx", "new pack"),
        (".git/COMMIT_EDITMSG", "the person's work"),
        (".git/ORIG_HEAD", "1111"),
        (".git/FETCH_HEAD", "1111"),
        (".git/packed-refs", "packed"),
        (".git/worktrees/w/HEAD", "ref: refs/heads/other"),
        (".git/worktrees/w/index", "index"),
        (".git/modules/lib/HEAD", "ref: refs/heads/other"),
    ];
    let got = run_one(&mut store.new_task().unwrap(), &ws, move |root, _| {
        for (path, content) in written {
            write(root, path, content);
        }
        fs::remove_file(root.join(".git/MERGE_HEAD")).unwrap();
    });
    for (path, content) in written {
        assert_eq!(text(ws.root(), path), content, "{path}\n{}", got.notices());
    }
    assert!(!ws.root().join(".git/MERGE_HEAD").exists(), "{}", got.notices());
    assert!(!got.notices().contains(".git"), "{}", got.notices());
    assert!(matches!(store.undo_last(ws.root(), false), Err(StoreError::NothingToUndo)));
}

#[test]
fn everything_else_in_git_stays_strict() {
    let (dir, ws) = repository();
    let (_home, store) = store();
    let before = tree(&dir.path().join(".git"));
    let got = run_one(&mut store.new_task().unwrap(), &ws, |root, _| {
        for path in [
            "config",
            "config.worktree",
            "hooks/pre-commit",
            "info/exclude",
            "commondir",
            "objects/info/alternates",
            "sequencer/todo",
            "rebase-merge/git-rebase-todo",
            "surprise",
            "surprise.lock",
            "worktrees/w/gitdir",
            "worktrees/w/config.worktree",
            "modules/lib/config",
            "modules/deep/lib/HEAD",
        ] {
            write(root, &format!(".git/{path}"), "evil");
        }
        // Allowed names, but not plain files.
        fs::remove_file(root.join(".git/index")).unwrap();
        symlink("../a.txt", root.join(".git/index")).unwrap();
        mode(&root.join(".git/refs/heads/main"), 0o755);
        fs::hard_link(root.join("a.txt"), root.join(".git/refs/heads/twin")).unwrap();
    });
    let after = tree(&dir.path().join(".git"));
    let files = |list: &[String]| list.iter().filter(|line| !line.contains("/ ")).cloned().collect::<Vec<_>>();
    assert_eq!(files(&after), files(&before), "{}", got.notices());
}

#[test]
fn a_git_folder_that_was_replaced_is_put_back() {
    let (dir, ws) = repository();
    let (_home, store) = store();
    run_one(&mut store.new_task().unwrap(), &ws, |root, _| {
        fs::rename(root.join(".git"), root.join("old")).unwrap();
        write(root, ".git/HEAD", "ref: refs/heads/evil");
    });
    assert_eq!(text(dir.path(), ".git/HEAD"), "ref: refs/heads/main\n");
}

#[test]
fn a_git_part_that_became_a_link_is_put_back_with_what_was_in_it() {
    let (dir, ws) = repository();
    let (_home, store) = store();
    let got = run_one(&mut store.new_task().unwrap(), &ws, |root, _| {
        fs::rename(root.join(".git/refs"), root.join("refs-elsewhere")).unwrap();
        symlink("../refs-elsewhere", root.join(".git/refs")).unwrap();
    });
    assert!(!dir.path().join(".git/refs").is_symlink(), "{}", got.notices());
    assert_eq!(text(dir.path(), ".git/refs/heads/main"), "1111", "{}", got.notices());
}
