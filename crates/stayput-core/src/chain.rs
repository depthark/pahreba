//! The SQLite table behind the journal: one hash chain for all tasks (decision 0008).

use std::{
    io,
    path::Path,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use rusqlite::{Connection, OptionalExtension as _, TransactionBehavior, params};
use sha2::{Digest as _, Sha256};
use stayput_contracts::{Hash, Label};

use crate::{
    files::{hash, hex},
    listing,
    store::StoreError,
};

/// A journal record of the public interface.
pub(crate) const RECORD: &str = "record";
/// The workspace as it was before a command.
pub(crate) const SNAPSHOT: &str = "snapshot";
/// What an effect changed, for undo.
pub(crate) const CHANGES: &str = "changes";

pub(crate) struct Row {
    pub seq: u64,
    pub task: String,
    pub ts: u64,
    pub label: Label,
    pub payload: Vec<u8>,
}

const WAIT: Duration = Duration::from_secs(10);

/// Turns on the write-ahead log. SQLite does not wait here by itself when somebody else opens the same
/// new file, so that is done by hand.
fn use_log(conn: &Connection) -> rusqlite::Result<()> {
    let start = Instant::now();
    loop {
        match conn.pragma_update(None, "journal_mode", "WAL") {
            Err(error)
                if error.sqlite_error_code() == Some(rusqlite::ErrorCode::DatabaseBusy) && start.elapsed() < WAIT =>
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            other => return other,
        }
    }
}

pub(crate) fn connect(path: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open(path)?;
    conn.busy_timeout(WAIT)?;
    use_log(&conn)?;
    // A commit must survive power loss: the effect follows right after it.
    conn.execute_batch(
        "PRAGMA synchronous=FULL;
         PRAGMA fullfsync=ON;
         PRAGMA checkpoint_fullfsync=ON;
         CREATE TABLE IF NOT EXISTS event(
             seq INTEGER PRIMARY KEY, task TEXT NOT NULL, ts INTEGER NOT NULL, kind TEXT NOT NULL,
             label TEXT NOT NULL, payload BLOB NOT NULL, prev BLOB NOT NULL, hash BLOB NOT NULL
         ) STRICT;
         CREATE TABLE IF NOT EXISTS part(hash BLOB PRIMARY KEY, data BLOB NOT NULL) STRICT;",
    )?;
    Ok(conn)
}

/// Everything about one entry, the label included, goes into its hash.
fn link(seq: u64, ts: u64, task: &str, kind: &str, label: &str, prev: &[u8], payload: &[u8]) -> Hash {
    let mut hasher = Sha256::new();
    hasher.update(b"stayput.j1");
    hasher.update(seq.to_le_bytes());
    hasher.update(ts.to_le_bytes());
    for part in [task, kind, label] {
        hasher.update((part.len() as u64).to_le_bytes());
        hasher.update(part);
    }
    hasher.update(prev);
    hasher.update(hash(payload));
    hasher.finalize().into()
}

pub(crate) fn append(
    conn: &mut Connection,
    task: &str,
    kind: &str,
    label: Label,
    payload: &[u8],
) -> rusqlite::Result<u64> {
    append_with(conn, task, kind, label, payload, &[])
}

/// Like [`append`], storing in the same transaction the parts that the entry names by hash.
pub(crate) fn append_with(
    conn: &mut Connection,
    task: &str,
    kind: &str,
    label: Label,
    payload: &[u8],
    parts: &[(Hash, Vec<u8>)],
) -> rusqlite::Result<u64> {
    let label = serde_json::to_string(&label).unwrap_or_default();
    let ts = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    // Immediate: two tasks must not build on the same last entry.
    let transaction = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let last: Option<(u64, Vec<u8>)> = transaction
        .query_row("SELECT seq, hash FROM event ORDER BY seq DESC LIMIT 1", [], |row| {
            Ok((row.get::<_, i64>(0)? as u64, row.get(1)?))
        })
        .optional()?;
    let (seq, prev) = last.map_or((1, vec![0; 32]), |(seq, hash)| (seq + 1, hash));
    let this = link(seq, ts, task, kind, &label, &prev, payload);
    transaction.execute(
        "INSERT INTO event(seq, task, ts, kind, label, payload, prev, hash) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
        params![seq as i64, task, ts as i64, kind, label, payload, prev, this.as_slice()],
    )?;
    for (name, data) in parts {
        transaction
            .execute("INSERT OR IGNORE INTO part(hash, data) VALUES (?1, ?2)", params![name.as_slice(), data])?;
    }
    transaction.commit()?;
    Ok(seq)
}

/// Entries of one kind, of one task or of all, oldest first.
pub(crate) fn rows(conn: &Connection, task: Option<&str>, kind: &str) -> rusqlite::Result<Vec<Row>> {
    let mut statement = conn.prepare(
        "SELECT seq, task, ts, label, payload FROM event WHERE kind = ?1 AND (?2 IS NULL OR task = ?2) ORDER BY seq",
    )?;
    let rows = statement.query_map(params![kind, task], |row| {
        let label: Option<String> = row.get(3).ok();
        Ok(Row {
            seq: row.get::<_, i64>(0)? as u64,
            task: row.get(1)?,
            ts: row.get::<_, i64>(2)? as u64,
            // A label that cannot be read is the worst one there is.
            label: label.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or(Label::UNKNOWN),
            payload: row.get(4)?,
        })
    })?;
    rows.collect()
}

pub(crate) fn part(conn: &Connection, name: &Hash) -> rusqlite::Result<Option<Vec<u8>>> {
    conn.query_row("SELECT data FROM part WHERE hash = ?1", [name.as_slice()], |row| row.get(0)).optional()
}

/// The newest snapshot entry of this folder.
pub(crate) fn latest_snapshot(conn: &Connection, workspace: &Path) -> rusqlite::Result<Option<Vec<u8>>> {
    let mut statement = conn.prepare("SELECT payload FROM event WHERE kind = ?1 ORDER BY seq DESC")?;
    let mut rows = statement.query([SNAPSHOT])?;
    // The folder is written the same way in every entry of it.
    let wanted = format!("\"workspace\":{}", serde_json::to_string(workspace).unwrap_or_default());
    while let Some(row) = rows.next()? {
        let payload: Vec<u8> = row.get(0)?;
        if payload.windows(wanted.len()).any(|window| window == wanted.as_bytes()) {
            return Ok(Some(payload));
        }
    }
    Ok(None)
}

/// Only damage is called damage. A full disk or a locked file is a problem of the system.
pub(crate) fn sql_error(error: &rusqlite::Error, seq: u64) -> StoreError {
    use rusqlite::ErrorCode as Code;
    let kind = match error.sqlite_error_code() {
        Some(Code::DiskFull) => io::ErrorKind::StorageFull,
        Some(
            Code::SystemIoFailure
            | Code::CannotOpen
            | Code::ReadOnly
            | Code::PermissionDenied
            | Code::DatabaseBusy
            | Code::DatabaseLocked
            | Code::OutOfMemory
            | Code::FileLockingProtocolFailed
            | Code::NoLargeFileSupport,
        ) => io::ErrorKind::Other,
        _ => return StoreError::Damaged { seq },
    };
    StoreError::Io(io::Error::new(kind, error.to_string()))
}

/// Walks the whole chain and returns its head.
pub(crate) fn verify(conn: &Connection, known_head: Option<&str>) -> Result<String, StoreError> {
    let mut expected = 1u64;
    let damaged = |seq| move |error: rusqlite::Error| sql_error(&error, seq);
    let mut statement = conn
        .prepare("SELECT seq, ts, task, kind, label, prev, payload, hash FROM event ORDER BY seq")
        .map_err(damaged(0))?;
    let mut rows = statement.query([]).map_err(damaged(0))?;
    let mut head = vec![0u8; 32];
    let mut found = known_head.is_none_or(|known| known == hex(&head));
    while let Some(row) = rows.next().map_err(damaged(expected))? {
        let read = || -> rusqlite::Result<_> {
            let seq = row.get::<_, i64>(0)? as u64;
            let ts = row.get::<_, i64>(1)? as u64;
            let (task, kind, label): (String, String, String) = (row.get(2)?, row.get(3)?, row.get(4)?);
            let (prev, payload, stored): (Vec<u8>, Vec<u8>, Vec<u8>) = (row.get(5)?, row.get(6)?, row.get(7)?);
            let computed = link(seq, ts, &task, &kind, &label, &prev, &payload);
            Ok((seq == expected && prev == head && stored == computed, stored))
        };
        let (good, stored) = read().map_err(damaged(expected))?;
        if !good {
            return Err(StoreError::Damaged { seq: expected });
        }
        head = stored;
        found = found || known_head == Some(hex(&head).as_str());
        expected += 1;
    }
    if !found {
        return Err(StoreError::Truncated);
    }
    listing::check(conn)?;
    Ok(hex(&head))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed step must fail the test")]
mod tests {
    use super::*;

    #[test]
    fn a_label_that_cannot_be_read_is_the_worst_one() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = connect(&dir.path().join("j.db")).unwrap();
        append(&mut conn, "t", RECORD, Label::USER, b"{}").unwrap();
        assert_eq!(rows(&conn, None, RECORD).unwrap()[0].label, Label::USER);
        conn.execute("UPDATE event SET label = 'nonsense'", []).unwrap();
        assert_eq!(rows(&conn, None, RECORD).unwrap()[0].label, Label::UNKNOWN);
    }

    #[test]
    fn a_full_disk_is_not_damage() {
        let failure = |code| rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(code), None);
        let full = sql_error(&failure(rusqlite::ffi::SQLITE_FULL), 3);
        assert!(matches!(full, StoreError::Io(error) if error.kind() == io::ErrorKind::StorageFull));
        assert!(matches!(sql_error(&failure(rusqlite::ffi::SQLITE_CORRUPT), 3), StoreError::Damaged { seq: 3 }));
    }
}
