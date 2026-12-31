//! The journal on disk: damage is found, only the user can read it, running tasks can be stopped.
#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used, reason = "a failed step must fail the test")]
#![allow(clippy::print_stdout, reason = "the measurement is printed")]

use std::{
    env, fs,
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};

use pahreba_contracts::{Label, Record};
use pahreba_core::{Store, StoreError, TaskState};

fn text(n: usize) -> Record {
    Record::UserInput { text: format!("entry number {n}") }
}

/// A store with one task of five entries, and its head.
fn written() -> (tempfile::TempDir, Store, String) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    let mut journal = store.new_task().unwrap();
    for n in 0..5 {
        journal.append(text(n), Label::FOREIGN).unwrap();
    }
    let head = store.verify(None).unwrap();
    (dir, store, head)
}

fn sql(folder: &Path, statement: &str) {
    let conn = rusqlite::Connection::open(folder.join("journal.db")).unwrap();
    assert_eq!(conn.execute(statement, []).unwrap(), 1);
}

#[test]
fn verify_finds_every_kind_of_change() {
    for statement in [
        "UPDATE event SET payload = CAST(replace(CAST(payload AS TEXT), 'number 2', 'number 7') AS BLOB) WHERE seq = 3",
        "UPDATE event SET label = replace(label, 'foreign', 'user') WHERE seq = 3",
        "UPDATE event SET task = 'other' WHERE seq = 3",
        "UPDATE event SET ts = ts + 1 WHERE seq = 3",
        "DELETE FROM event WHERE seq = 3",
    ] {
        let (dir, store, head) = written();
        assert_eq!(store.verify(Some(&head)).unwrap(), head);
        sql(dir.path(), statement);
        assert!(matches!(store.verify(None), Err(StoreError::Damaged { seq: 3 })), "{statement}");
    }
}

#[test]
fn verify_finds_a_changed_byte_in_the_file() {
    let (dir, store, _) = written();
    // Move everything from the write-ahead file into the main one first.
    let conn = rusqlite::Connection::open(dir.path().join("journal.db")).unwrap();
    conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())).unwrap();
    drop(conn);
    let path = dir.path().join("journal.db");
    let mut bytes = fs::read(&path).unwrap();
    let at = bytes.windows(8).position(|window| window == b"number 2").unwrap();
    bytes[at] ^= 1;
    fs::write(&path, bytes).unwrap();
    assert!(matches!(store.verify(None), Err(StoreError::Damaged { seq: 3 })));
}

#[test]
fn verify_finds_a_cut_end_only_with_a_known_head() {
    let (dir, store, head) = written();
    sql(dir.path(), "DELETE FROM event WHERE seq = 5");
    assert!(store.verify(None).is_ok());
    assert!(matches!(store.verify(Some(&head)), Err(StoreError::Truncated)));
}

#[test]
fn a_damaged_journal_is_not_continued() {
    let (dir, store, _) = written();
    let id = store.tasks().unwrap()[0].id.clone();
    sql(dir.path(), "UPDATE event SET label = '?' WHERE seq = 2");
    assert!(matches!(store.open_task(&id), Err(StoreError::Damaged { seq: 2 })));
    assert!(matches!(store.open_task("../x"), Err(StoreError::NoSuchTask)));
}

#[cfg(unix)]
#[test]
fn only_the_user_can_read_the_data_folder() {
    use std::os::unix::fs::PermissionsExt as _;
    let parent = tempfile::tempdir().unwrap();
    let folder = parent.path().join("home");
    let store = Store::open(&folder).unwrap();
    let mut journal = store.new_task().unwrap();
    journal.append(text(1), Label::USER).unwrap();
    let mut folders = vec![folder.clone()];
    let mut seen = 0;
    while let Some(next) = folders.pop() {
        assert_eq!(fs::metadata(&next).unwrap().permissions().mode() & 0o777, 0o700, "{next:?}");
        for entry in fs::read_dir(next).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                seen += 1;
                assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600, "{path:?}");
            }
        }
    }
    assert!(seen >= 3);
}

/// Run as a child process by the test below.
#[test]
#[ignore = "helper"]
fn holder() {
    let Ok(folder) = env::var("PAHREBA_HOLD") else { return };
    let store = Store::open(Path::new(&folder)).unwrap();
    let mut journal = store.new_task().unwrap();
    journal.append(text(1), Label::USER).unwrap();
    fs::write(Path::new(&folder).join("ready"), "").unwrap();
    thread::sleep(Duration::from_secs(60));
}

#[test]
fn stop_all_stops_running_tasks() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    let mut child = Command::new(env::current_exe().unwrap())
        .args(["holder", "--exact", "--ignored"])
        .env("PAHREBA_HOLD", dir.path())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let until = Instant::now() + Duration::from_secs(20);
    while !dir.path().join("ready").exists() {
        assert!(Instant::now() < until, "the child did not start");
        thread::sleep(Duration::from_millis(10));
    }
    let task = store.tasks().unwrap().remove(0);
    assert_eq!(task.state, TaskState::Running);
    assert!(store.open_task(&task.id).is_err());
    let waiter = thread::spawn(move || child.wait().unwrap());
    assert_eq!(store.stop_all().unwrap(), 1);
    assert!(!waiter.join().unwrap().success());
    assert_eq!(store.tasks().unwrap()[0].state, TaskState::Interrupted);
    assert_eq!(store.stop_all().unwrap(), 0);
}

#[test]
#[ignore = "measurement"]
fn durable_append_p95() {
    let dir = tempfile::tempdir().unwrap();
    let mut journal = Store::open(dir.path()).unwrap().new_task().unwrap();
    let record = Record::UserInput { text: "x".repeat(1024) };
    let mut times: Vec<Duration> = (0..1000)
        .map(|_| {
            let start = Instant::now();
            journal.append(record.clone(), Label::USER).unwrap();
            start.elapsed()
        })
        .collect();
    times.sort();
    println!("durable append of 1 KiB, 1000 times: p50 {:?}, p95 {:?}, max {:?}", times[499], times[949], times[999]);
}

#[test]
fn many_may_open_a_new_folder_at_the_same_time() {
    for _ in 0..20 {
        let home = tempfile::tempdir().unwrap();
        let start = std::sync::Barrier::new(8);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    start.wait();
                    Store::open(&home.path().join("home")).map(drop).unwrap();
                });
            }
        });
    }
}
