//! Wave 3 (attacker): findings against `Store` / workspace isolation.

use vatra_contracts::{Label, Record};
use vatra_core::Store;

/// Finding 2 (medium): the lock in `Store::take` is keyed by task id, not by workspace. Two
/// `vatra` processes started on the SAME folder each get a fresh id and so each get the lock:
/// nothing stops two tasks running in one workspace at once. Each task's before/after snapshot
/// is then compared against a workspace the other task is also changing, so one task's
/// `check`/`settle` can revert or quarantine the other task's legitimate, still-in-progress
/// writes as if they were a forbidden change made by its own sandboxed command.
#[test]
#[ignore = "wave 3 finding 2: Store::take locks by task id, not by workspace (crates/vatra-core/src/store.rs)"]
fn a_second_task_on_the_same_workspace_must_wait_for_the_first() {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let store = Store::open(data.path()).unwrap();
    let workspace = dir.path().to_string_lossy().into_owned();
    let mut a = store.new_task().unwrap();
    a.append(Record::TaskStarted { workspace: workspace.clone(), provider: "p".into(), model: "m".into() }, Label::USER)
        .unwrap();
    // A second task on the exact same folder, while the first is still open (not dropped, so its
    // snapshot/diff window has not closed): this must be refused, or the two tasks can revert or
    // quarantine each other's changes. Today it silently succeeds: no per-workspace lock exists.
    let second = store.new_task();
    assert!(second.is_err(), "a second task on the same workspace was started while the first was still open");
    drop(a);
}
