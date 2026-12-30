//! CONTRACT: the public functions are changed only by the lead architect. Built in wave 2.
//!
//! Vatra's data folder: journal, saved file contents and locks of running tasks (decision 0008).

use std::path::Path;

use vatra_contracts::Exit;

use crate::journal::Journal;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("this is not built yet")]
    NotBuilt,
    #[error("Vatra's data folder cannot be used: {0}")]
    Io(#[from] std::io::Error),
    #[error("the journal is damaged at entry {seq}")]
    Damaged { seq: u64 },
    #[error("the end of the journal is missing")]
    Truncated,
    #[error("there is no such task")]
    NoSuchTask,
    #[error("there is nothing to undo")]
    NothingToUndo,
    #[error("these files changed since, nothing was undone: {}", .0.join(", "))]
    ChangedSince(Vec<String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskState {
    /// Another `vatra` holds the lock.
    Running,
    AwaitingApproval,
    /// The process ended in the middle.
    Interrupted,
    Finished(Exit),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskSummary {
    pub id: String,
    pub text: String,
    pub started_unix_ms: u64,
    pub state: TaskState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UndoReport {
    pub restored: Vec<String>,
    pub removed: Vec<String>,
    /// Changed files that were not saved before, such as ignored ones.
    pub not_restored: Vec<String>,
}

#[derive(Debug)]
pub struct Store {
    _private: (),
}

impl Store {
    /// Opens the folder, normally `~/.vatra`, and creates it for this user only.
    pub fn open(_folder: &Path) -> Result<Self, StoreError> {
        Err(StoreError::NotBuilt)
    }

    /// Starts a task and takes its lock. The lock is free again when the journal is dropped.
    pub fn new_task(&self) -> Result<Journal, StoreError> {
        Err(StoreError::NotBuilt)
    }

    /// Opens a task that is not running, for `Agent::resume`.
    pub fn open_task(&self, _id: &str) -> Result<Journal, StoreError> {
        Err(StoreError::NotBuilt)
    }

    /// Newest first.
    pub fn tasks(&self) -> Result<Vec<TaskSummary>, StoreError> {
        Err(StoreError::NotBuilt)
    }

    /// Takes back the newest effect that can be undone. With `force`, files that changed since are
    /// saved first and then restored too.
    pub fn undo_last(&self, _force: bool) -> Result<UndoReport, StoreError> {
        Err(StoreError::NotBuilt)
    }

    /// Checks the hash chain and returns its head. `known_head` also finds a cut end.
    pub fn verify(&self, _known_head: Option<&str>) -> Result<String, StoreError> {
        Err(StoreError::NotBuilt)
    }

    /// Stops all running tasks with their commands and returns how many there were.
    pub fn stop_all(&self) -> Result<usize, StoreError> {
        Err(StoreError::NotBuilt)
    }
}
