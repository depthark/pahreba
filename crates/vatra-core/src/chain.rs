//! The SQLite table behind the journal: one hash chain for all tasks (decision 0008).

use std::{
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use rusqlite::{Connection, OptionalExtension as _, TransactionBehavior, params};
use sha2::{Digest as _, Sha256};
use vatra_contracts::{Hash, Label};

use crate::{
    files::{hash, hex},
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

pub(crate) fn connect(path: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open(path)?;
    conn.busy_timeout(Duration::from_secs(10))?;
    // A commit must survive power loss: the effect follows right after it.
    conn.execute_batch(
        "PRAGMA journal_mode=WAL;
         PRAGMA synchronous=FULL;
         PRAGMA fullfsync=ON;
         PRAGMA checkpoint_fullfsync=ON;
         CREATE TABLE IF NOT EXISTS event(
             seq INTEGER PRIMARY KEY, task TEXT NOT NULL, ts INTEGER NOT NULL, kind TEXT NOT NULL,
             label TEXT NOT NULL, payload BLOB NOT NULL, prev BLOB NOT NULL, hash BLOB NOT NULL
         ) STRICT;",
    )?;
    Ok(conn)
}

/// Everything about one entry, the label included, goes into its hash.
fn link(seq: u64, ts: u64, task: &str, kind: &str, label: &str, prev: &[u8], payload: &[u8]) -> Hash {
    let mut hasher = Sha256::new();
    hasher.update(b"vatra.j1");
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

/// Walks the whole chain and returns its head.
pub(crate) fn verify(conn: &Connection, known_head: Option<&str>) -> Result<String, StoreError> {
    let mut expected = 1u64;
    let damaged = |seq| move |_: rusqlite::Error| StoreError::Damaged { seq };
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
    if found { Ok(hex(&head)) } else { Err(StoreError::Truncated) }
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
}
