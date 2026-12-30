//! CONTRACT: the public functions are changed only by the lead architect.
//!
//! Vatra's data folder: journal, saved file contents and locks of running tasks (decision 0008).

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use rusqlite::Connection;
use vatra_contracts::{Exit, Label, Record};

use crate::{
    blobs::Blobs,
    chain,
    files::set_mode,
    journal::{Disk, Entry, Journal},
    locks,
    snapshot::{self, Change, ChangeSet, Snapshot},
};

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("Vatra's data folder cannot be used: {0}")]
    Io(#[from] std::io::Error),
    #[error("the journal is damaged at entry {seq}")]
    Damaged { seq: u64 },
    #[error("the end of the journal is missing")]
    Truncated,
    #[error("the task is running in another vatra")]
    Running,
    #[error("a task is working in this folder")]
    FolderBusy,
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

enum Found {
    Changes(ChangeSet),
    Interrupted(Snapshot),
}

#[derive(Debug)]
pub struct Store {
    folder: PathBuf,
}

fn db_error(error: rusqlite::Error) -> StoreError {
    StoreError::Io(std::io::Error::other(error))
}

impl Store {
    /// Opens the folder, normally `~/.vatra`, and creates it for this user only.
    pub fn open(folder: &Path) -> Result<Self, StoreError> {
        for part in ["", "blobs", "run"] {
            let path = folder.join(part);
            fs::create_dir_all(&path)?;
            set_mode(&path, 0o700)?;
        }
        let store = Self { folder: folder.canonicalize()? };
        let database = store.database();
        // Created empty with the right mode first; SQLite gives its side files the same one.
        fs::OpenOptions::new().create(true).append(true).open(&database)?;
        set_mode(&database, 0o600)?;
        store.connect()?;
        Ok(store)
    }

    fn database(&self) -> PathBuf {
        self.folder.join("journal.db")
    }

    fn connect(&self) -> Result<Connection, StoreError> {
        chain::connect(&self.database()).map_err(|_| StoreError::Damaged { seq: 0 })
    }

    fn lock_file(&self, id: &str) -> PathBuf {
        self.folder.join("run").join(format!("{id}.lock"))
    }

    fn pid_file(&self, id: &str) -> PathBuf {
        self.folder.join("run").join(format!("{id}.pid"))
    }

    fn take(&self, id: &str) -> Result<Disk, StoreError> {
        let lock = locks::try_lock(&self.lock_file(id))?.ok_or(StoreError::Running)?;
        locks::write_owner(&self.pid_file(id))?;
        Ok(Disk {
            conn: self.connect()?,
            task: id.to_owned(),
            folder: self.folder.clone(),
            _lock: lock,
            folder_lock: None,
        })
    }

    /// Starts a task and takes its lock. The lock is free again when the journal is dropped.
    pub fn new_task(&self) -> Result<Journal, StoreError> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
        let id = format!("{ms:x}-{:x}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        Ok(Journal::on_disk(self.take(&id)?, Vec::new()))
    }

    /// Opens a task that is not running, for `Agent::resume`.
    pub fn open_task(&self, id: &str) -> Result<Journal, StoreError> {
        // The id becomes part of a file name.
        if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-') {
            return Err(StoreError::NoSuchTask);
        }
        let conn = self.connect()?;
        // A task is never continued on a journal that somebody changed.
        chain::verify(&conn, None)?;
        let entries = entries(&conn, Some(id))?;
        if entries.is_empty() {
            return Err(StoreError::NoSuchTask);
        }
        Ok(Journal::on_disk(self.take(id)?, entries.into_iter().map(|(_, _, entry)| entry).collect()))
    }

    /// Newest first.
    pub fn tasks(&self) -> Result<Vec<TaskSummary>, StoreError> {
        let conn = self.connect()?;
        let mut tasks: Vec<TaskSummary> = Vec::new();
        for (id, ts, entry) in entries(&conn, None)? {
            let at = match tasks.iter().position(|task| task.id == id) {
                Some(at) => at,
                None => {
                    let state = TaskState::Interrupted;
                    tasks.push(TaskSummary { id, text: String::new(), started_unix_ms: ts, state });
                    tasks.len() - 1
                }
            };
            let Some(task) = tasks.get_mut(at) else { continue };
            match entry.record {
                Record::UserInput { text } if task.text.is_empty() => task.text = text,
                Record::TaskFinished { exit } => {
                    task.state = match exit {
                        Exit::AwaitingApproval => TaskState::AwaitingApproval,
                        Exit::Interrupted => TaskState::Interrupted,
                        other => TaskState::Finished(other),
                    }
                }
                // Undo does not continue a task. Anything else does.
                Record::Undone { .. } => {}
                _ => task.state = TaskState::Interrupted,
            }
        }
        for task in &mut tasks {
            if locks::is_held(&self.lock_file(&task.id)) {
                task.state = TaskState::Running;
            }
        }
        tasks.reverse();
        Ok(tasks)
    }

    /// Takes back the newest effect that can be undone. With `force`, files that changed since are
    /// saved first and then restored too.
    pub fn undo_last(&self, force: bool) -> Result<UndoReport, StoreError> {
        let mut conn = self.connect()?;
        chain::verify(&conn, None)?;
        let undone: HashSet<u64> = entries(&conn, None)?
            .into_iter()
            .filter_map(|(_, _, entry)| match entry.record {
                Record::Undone { intent_seq } => Some(intent_seq),
                _ => None,
            })
            .collect();
        let mut blobs = Blobs::Folder(self.folder.join("blobs"));
        for (seq, task, found) in self.effects(&conn, &undone)? {
            let folder = match &found {
                Found::Changes(set) => &set.workspace,
                Found::Interrupted(snapshot) => &snapshot.workspace,
            };
            // A running task would take the restored files for changes of its own command.
            let _lock = locks::hold_folder(&self.folder.join("run"), folder)?.ok_or(StoreError::FolderBusy)?;
            let set = match found {
                Found::Changes(set) => set,
                Found::Interrupted(snapshot) => {
                    let quarantine = self.folder.join("quarantine").join(seq.to_string());
                    let (_, mut set) = snapshot::settle(Some(&self.folder), &snapshot, &blobs, Some(&quarantine))?;
                    set.unsure = true;
                    set
                }
            };
            let Some(report) = self.undo_set(&set, &mut blobs, force)? else { continue };
            let record = Record::Undone { intent_seq: seq };
            let payload = serde_json::to_vec(&record).map_err(std::io::Error::other)?;
            // An empty label, so that a continued task keeps the label it had.
            chain::append(&mut conn, &task, chain::RECORD, Label::EMPTY, &payload).map_err(db_error)?;
            return Ok(report);
        }
        Err(StoreError::NothingToUndo)
    }

    /// Effects that are not undone yet, newest first. Running tasks are left alone.
    fn effects(&self, conn: &Connection, undone: &HashSet<u64>) -> Result<Vec<(u64, String, Found)>, StoreError> {
        let mut found = Vec::new();
        for row in chain::rows(conn, None, chain::CHANGES).map_err(db_error)? {
            let set: ChangeSet =
                serde_json::from_slice(&row.payload).map_err(|_| StoreError::Damaged { seq: row.seq })?;
            found.push((set.intent_seq, row.task, Found::Changes(set)));
        }
        // A command that was interrupted has a snapshot and nothing else.
        for row in chain::rows(conn, None, chain::SNAPSHOT).map_err(db_error)? {
            let snapshot: Snapshot =
                serde_json::from_slice(&row.payload).map_err(|_| StoreError::Damaged { seq: row.seq })?;
            if !found.iter().any(|(seq, ..)| *seq == snapshot.intent_seq) {
                found.push((snapshot.intent_seq, row.task, Found::Interrupted(snapshot)));
            }
        }
        found.retain(|(seq, task, _)| !undone.contains(seq) && !locks::is_held(&self.lock_file(task)));
        found.sort_by_key(|(seq, ..)| std::cmp::Reverse(*seq));
        Ok(found)
    }

    /// `None` when this effect left nothing to take back.
    fn undo_set(&self, set: &ChangeSet, blobs: &mut Blobs, force: bool) -> Result<Option<UndoReport>, StoreError> {
        let root = &set.workspace;
        let mut pending: Vec<&Change> = Vec::new();
        let mut drifted = Vec::new();
        let mut not_restored = Vec::new();
        for change in &set.changes {
            if !snapshot::restorable(change) {
                not_restored.push(change.path.clone());
                continue;
            }
            let now = snapshot::current(root, &change.path);
            if now == change.before {
                continue;
            }
            // What is inside a new folder is checked entry by entry.
            if now != change.after {
                drifted.push(change.path.clone());
            }
            pending.push(change);
        }
        if pending.is_empty() {
            return Ok(None);
        }
        for (unit, after) in &set.units {
            if snapshot::digest(root, unit) != *after {
                drifted.push(unit.clone());
            }
        }
        // Nobody knows which changes of an interrupted command are the user's.
        if set.unsure {
            drifted.extend(pending.iter().map(|change| change.path.clone()));
        }
        if !drifted.is_empty() {
            drifted.sort();
            drifted.dedup();
            if !force {
                return Err(StoreError::ChangedSince(drifted));
            }
            self.keep(set, &drifted, blobs)?;
        }
        let (restored, removed, left) = snapshot::restore(root, &pending, blobs);
        not_restored.extend(left);
        Ok(Some(UndoReport { restored, removed, not_restored }))
    }

    /// Copies what `--force` is about to overwrite to `saved/<effect>/`.
    fn keep(&self, set: &ChangeSet, paths: &[String], blobs: &mut Blobs) -> Result<(), StoreError> {
        let folder = self.folder.join("saved").join(set.intent_seq.to_string());
        for path in paths {
            let from = set.workspace.join(path);
            if fs::symlink_metadata(&from).is_ok_and(|meta| meta.is_file()) {
                let saved = blobs.save(&from)?;
                let content = blobs.load(&saved)?;
                let to = folder.join(path);
                if let Some(parent) = to.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::write(&to, content)?;
                set_mode(&to, 0o600)?;
            }
        }
        Ok(())
    }

    /// Checks the hash chain and returns its head. `known_head` also finds a cut end.
    pub fn verify(&self, known_head: Option<&str>) -> Result<String, StoreError> {
        chain::verify(&self.connect()?, known_head)
    }

    /// Stops all running tasks with their commands and returns how many there were.
    pub fn stop_all(&self) -> Result<usize, StoreError> {
        let mut stopped = 0;
        for entry in fs::read_dir(self.folder.join("run"))? {
            let lock = entry?.path();
            if lock.extension().is_some_and(|ending| ending == "lock")
                && locks::stop(&lock, &lock.with_extension("pid"))
            {
                stopped += 1;
            }
        }
        Ok(stopped)
    }
}

/// Records with their task and time, oldest first.
fn entries(conn: &Connection, task: Option<&str>) -> Result<Vec<(String, u64, Entry)>, StoreError> {
    chain::rows(conn, task, chain::RECORD)
        .map_err(|_| StoreError::Damaged { seq: 0 })?
        .into_iter()
        .map(|row| {
            let record = serde_json::from_slice(&row.payload).map_err(|_| StoreError::Damaged { seq: row.seq })?;
            Ok((row.task, row.ts, Entry { seq: row.seq, label: row.label, record }))
        })
        .collect()
}
