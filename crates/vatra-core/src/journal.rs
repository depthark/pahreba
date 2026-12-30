//! The journal: everything that happened, in order.
//!
//! CONTRACT: the public functions and [`Intent`] are changed only by the lead architect. This first
//! version keeps entries in memory; the SQLite version keeps the same interface (decision 0008).

use vatra_contracts::{Effect, Label, Record};
use vatra_guard::Permit;

/// A permitted effect that the journal has stored. Only [`Journal::begin`] makes one, and executing
/// a tool uses it up.
///
/// ```compile_fail
/// fn forge(permit: vatra_guard::Permit) -> vatra_core::Intent { vatra_core::Intent { permit, seq: 1 } }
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

#[derive(Debug, Default)]
pub struct Journal {
    entries: Vec<Entry>,
}

impl Journal {
    #[must_use]
    pub fn in_memory() -> Self {
        Self::default()
    }

    /// Stores a record and returns its number.
    ///
    /// # Errors
    /// When the record is not safely stored. The task must stop then.
    pub fn append(&mut self, record: Record, label: Label) -> Result<u64, JournalError> {
        let seq = self.entries.len() as u64 + 1;
        self.entries.push(Entry { seq, label, record });
        Ok(seq)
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
}
