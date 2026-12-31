//! The journal: everything that happened, in order.
//!
//! CONTRACT: the public functions and [`Intent`] are changed only by the lead architect. Entries are
//! kept in SQLite for tasks of a [`crate::Store`], and in memory for tests (decision 0008).

use std::{
    fs::File,
    io,
    ops::Range,
    path::{Path, PathBuf},
};

use pahreba_contracts::{Effect, Label, Record};
use pahreba_guard::Permit;
use rusqlite::Connection;
use serde::Serialize;
use serde_json::Value;

use crate::{
    blobs::Blobs,
    chain, listing, locks,
    snapshot::{Snapshot, Tree},
};

/// Put where [`pahreba_guard::scan_secrets`] found something.
pub(crate) const REMOVED: &str = "[secret removed by Pahreba]";

pub(crate) type Scan = fn(&str) -> Vec<Range<usize>>;

/// A permitted effect that the journal has stored. Only [`Journal::begin`] makes one, and executing
/// a tool uses it up.
///
/// ```compile_fail
/// fn forge(permit: pahreba_guard::Permit) -> pahreba_core::Intent { pahreba_core::Intent { permit, seq: 1 } }
/// ```
#[derive(Debug)]
#[must_use]
pub struct Intent {
    permit: Permit,
    seq: u64,
}

impl Intent {
    #[must_use]
    pub fn effect(&self) -> &Effect {
        self.permit.effect()
    }
    #[must_use]
    pub fn permit(&self) -> &Permit {
        &self.permit
    }
    #[must_use]
    pub fn seq(&self) -> u64 {
        self.seq
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub seq: u64,
    pub label: Label,
    pub record: Record,
}

#[derive(Debug, thiserror::Error)]
pub enum JournalError {
    #[error("the journal could not be written: {0}")]
    Write(String),
}

/// The part of a journal that is on disk. Dropping it frees the task's lock.
#[derive(Debug)]
pub(crate) struct Disk {
    pub conn: Connection,
    pub task: String,
    pub folder: PathBuf,
    pub _lock: File,
    pub folder_lock: Option<File>,
}

#[derive(Debug, Default)]
pub struct Journal {
    entries: Vec<Entry>,
    disk: Option<Disk>,
    /// Internal entries of the journal in memory.
    notes: Vec<(&'static str, Vec<u8>)>,
    pub(crate) blobs: Blobs,
    /// Replaced only by tests.
    pub(crate) scan: Option<Scan>,
}

impl Journal {
    #[must_use]
    pub fn in_memory() -> Self {
        Self::default()
    }

    pub(crate) fn on_disk(disk: Disk, entries: Vec<Entry>) -> Self {
        let blobs = Blobs::Folder(disk.folder.join("blobs"));
        Self { entries, disk: Some(disk), blobs, ..Self::default() }
    }

    /// Stores a record and returns its number. Secrets are cut out of it first.
    ///
    /// # Errors
    /// When the record is not safely stored. The task must stop then.
    pub fn append(&mut self, record: Record, label: Label) -> Result<u64, JournalError> {
        let mut value = serde_json::to_value(&record).map_err(write_error)?;
        let (record, payload) = if self.redact_value(&mut value) {
            let payload = serde_json::to_vec(&value).map_err(write_error)?;
            (serde_json::from_value(value).map_err(write_error)?, payload)
        } else {
            (record, serde_json::to_vec(&value).map_err(write_error)?)
        };
        let seq = match &mut self.disk {
            Some(disk) => {
                chain::append(&mut disk.conn, &disk.task, chain::RECORD, label, &payload).map_err(write_error)?
            }
            None => self.entries.len() as u64 + 1,
        };
        self.entries.push(Entry { seq, label, record });
        Ok(seq)
    }

    /// Keeps other tasks out of the folder until the journal is dropped.
    pub(crate) fn hold_folder(&mut self, folder: &Path) -> io::Result<bool> {
        let Some(disk) = self.disk.as_mut().filter(|disk| disk.folder_lock.is_none()) else { return Ok(true) };
        disk.folder_lock = locks::hold_folder(&disk.folder.join("run"), folder)?;
        Ok(disk.folder_lock.is_some())
    }

    /// Turns a permit into an intent after storing it.
    ///
    /// # Errors
    /// When the intent is not safely stored. The effect must not happen then.
    pub fn begin(&mut self, call_id: &str, permit: Permit, label: Label) -> Result<Intent, JournalError> {
        let record = Record::Intent { call_id: call_id.to_owned(), effect: permit.effect().clone() };
        let seq = self.append(record, label)?;
        Ok(Intent { permit, seq })
    }

    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Stores data for undo and recovery, covered by the same hash chain.
    pub(crate) fn note(&mut self, kind: &'static str, data: &impl Serialize) -> Result<(), JournalError> {
        let payload = serde_json::to_vec(data).map_err(write_error)?;
        match &mut self.disk {
            Some(disk) => {
                chain::append(&mut disk.conn, &disk.task, kind, Label::EMPTY, &payload).map_err(write_error)?;
            }
            None => self.notes.push((kind, payload)),
        }
        Ok(())
    }

    /// Stores a snapshot, its file list in parts (see [`listing`]).
    pub(crate) fn note_snapshot(&mut self, snapshot: &Snapshot) -> Result<(), JournalError> {
        let Some(disk) = &mut self.disk else { return self.note(chain::SNAPSHOT, snapshot) };
        let (listed, parts) = listing::pack(snapshot).map_err(write_error)?;
        let payload = serde_json::to_vec(&listed).map_err(write_error)?;
        chain::append_with(&mut disk.conn, &disk.task, chain::SNAPSHOT, Label::EMPTY, &payload, &parts)
            .map_err(write_error)?;
        Ok(())
    }

    /// The snapshot of this task before the effect `seq`.
    pub(crate) fn snapshot(&self, seq: u64) -> Result<Option<Snapshot>, JournalError> {
        for payload in self.notes(chain::SNAPSHOT)? {
            let listed: listing::Listed = serde_json::from_slice(&payload).map_err(write_error)?;
            if listed.intent_seq == seq {
                let conn = self.disk.as_ref().map(|disk| &disk.conn);
                let unpacked = listing::unpack(conn, listed);
                return unpacked.map(Some).ok_or_else(|| write_error("a part of a file list is damaged"));
            }
        }
        Ok(None)
    }

    /// The newest file list of this folder, of any task.
    pub(crate) fn last_tree(&self, workspace: &Path) -> Option<Tree> {
        listing::latest(&self.disk.as_ref()?.conn, workspace)
    }

    pub(crate) fn notes(&self, kind: &str) -> Result<Vec<Vec<u8>>, JournalError> {
        Ok(match &self.disk {
            Some(disk) => chain::rows(&disk.conn, Some(&disk.task), kind)
                .map_err(write_error)?
                .into_iter()
                .map(|row| row.payload)
                .collect(),
            None => self.notes.iter().filter(|(k, _)| *k == kind).map(|(_, payload)| payload.clone()).collect(),
        })
    }

    /// The id for `Store::open_task`, when the task is kept on disk.
    #[must_use]
    pub fn task_id(&self) -> Option<&str> {
        self.disk.as_ref().map(|disk| disk.task.as_str())
    }

    /// Pahreba's data folder, when there is one.
    pub(crate) fn folder(&self) -> Option<PathBuf> {
        self.disk.as_ref().map(|disk| disk.folder.clone())
    }

    pub(crate) fn redact(&self, text: &str) -> String {
        redact(text, self.scan.unwrap_or(pahreba_guard::scan_secrets))
    }

    /// Do the arguments of a call hold a secret, as they are written or as a tool will read them?
    /// `\u0041` is a letter there, and `\n` a new line.
    pub(crate) fn secret_in_args(&self, args: &str) -> bool {
        if self.redact(args) != args {
            return true;
        }
        // What is no JSON is refused later.
        let Ok(mut value) = serde_json::from_str::<Value>(args) else { return false };
        let written = value.to_string();
        self.redact(&written) != written || self.redact_value(&mut value)
    }

    /// Cuts secrets out of every string of a record. Says whether something was cut.
    fn redact_value(&self, value: &mut Value) -> bool {
        match value {
            Value::String(text) => {
                let clean = self.redact(text);
                let changed = clean != *text;
                *text = clean;
                changed
            }
            Value::Array(items) => items.iter_mut().fold(false, |cut, item| self.redact_value(item) | cut),
            Value::Object(map) => map.values_mut().fold(false, |cut, item| self.redact_value(item) | cut),
            _ => false,
        }
    }
}

fn write_error(error: impl std::fmt::Display) -> JournalError {
    JournalError::Write(error.to_string())
}

/// The text without what looks like a credential, as the journal keeps it.
#[must_use]
pub fn without_secrets(text: &str) -> String {
    redact(text, pahreba_guard::scan_secrets)
}

/// Replaces every found range. Ranges may overlap or cut a character in half.
pub(crate) fn redact(text: &str, scan: Scan) -> String {
    let mut ranges = scan(text);
    if ranges.is_empty() {
        return text.to_owned();
    }
    ranges.sort_by_key(|range| range.start);
    let mut out = String::new();
    let mut kept_from = 0;
    for range in ranges {
        let mut start = range.start.min(text.len());
        let mut end = range.end.min(text.len());
        while !text.is_char_boundary(start) {
            start -= 1;
        }
        while !text.is_char_boundary(end) {
            end += 1;
        }
        if start >= kept_from {
            out.push_str(text.get(kept_from..start).unwrap_or_default());
            out.push_str(REMOVED);
        }
        kept_from = kept_from.max(end);
    }
    out.push_str(text.get(kept_from..).unwrap_or_default());
    out
}
