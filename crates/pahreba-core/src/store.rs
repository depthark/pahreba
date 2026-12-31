//! CONTRACT: the public functions are changed only by the lead architect.
//!
//! Pahreba's data folder: journal, saved file contents and locks of running tasks (decision 0008).

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use pahreba_contracts::{Exit, Label, Record, Stop};
use rusqlite::Connection;

use crate::{
    agent::calls,
    blobs::Blobs,
    chain,
    files::set_mode,
    journal::{Disk, Entry, Journal},
    listing, locks,
    snapshot::{self, Change, ChangeSet},
};

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("Pahreba's data folder cannot be used: {0}")]
    Io(#[from] std::io::Error),
    #[error("the journal is damaged at entry {seq}")]
    Damaged { seq: u64 },
    #[error("the end of the journal is missing")]
    Truncated,
    #[error("the task is running in another pahreba")]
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
    /// Another `pahreba` holds the lock.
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UndoReport {
    pub restored: Vec<String>,
    pub removed: Vec<String>,
    /// Changed files that were not saved before, such as ignored ones.
    pub not_restored: Vec<String>,
    /// Git files that changed during an interrupted command. They are never touched.
    pub left_alone: Vec<String>,
    /// With `force`: files that changed since, copied to `kept_in` before they were touched.
    pub moved_aside: Vec<String>,
    pub kept_in: Option<PathBuf>,
}

enum Found {
    Changes(ChangeSet),
    Interrupted(listing::Listed),
}

impl Found {
    fn workspace(&self) -> &PathBuf {
        match self {
            Self::Changes(set) => &set.workspace,
            Self::Interrupted(snapshot) => &snapshot.workspace,
        }
    }
}

#[derive(Debug)]
pub struct Store {
    folder: PathBuf,
}

fn db_error(error: rusqlite::Error) -> StoreError {
    chain::sql_error(&error, 0)
}

impl Store {
    /// Opens the folder, normally `~/.pahreba`, and creates it for this user only.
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
        chain::connect(&self.database()).map_err(|error| self.named(db_error(error)))
    }

    /// On a full disk SQLite may only say that it cannot open the file. A try to write says why.
    fn named(&self, error: StoreError) -> StoreError {
        if !matches!(error, StoreError::Io(_)) {
            return error;
        }
        let probe = self.folder.join("run").join(format!("probe-{}", std::process::id()));
        let written = fs::write(&probe, [0; 64 * 1024]);
        let _ = fs::remove_file(&probe);
        match written {
            Err(full) if full.kind() == std::io::ErrorKind::StorageFull => StoreError::Io(full),
            _ => error,
        }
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
        if entries(&conn, Some(id))?.is_empty() {
            return Err(StoreError::NoSuchTask);
        }
        let disk = self.take(id)?;
        // A task is never continued on a journal that somebody changed.
        chain::verify(&conn, None)?;
        // Read under the lock: another pahreba may have continued the task a moment ago.
        let entries = entries(&conn, Some(id))?;
        Ok(Journal::on_disk(disk, entries.into_iter().map(|(_, _, entry)| entry).collect()))
    }

    /// The messages of the person in a task, oldest first. The journal is checked first.
    pub fn user_messages(&self, id: &str) -> Result<Vec<String>, StoreError> {
        let conn = self.connect()?;
        chain::verify(&conn, None)?;
        let entries = entries(&conn, Some(id))?;
        if entries.is_empty() {
            return Err(StoreError::NoSuchTask);
        }
        let said = |(_, _, entry): (String, u64, Entry)| match entry.record {
            Record::UserInput { text } => Some(text),
            _ => None,
        };
        Ok(entries.into_iter().filter_map(said).collect())
    }

    /// Copies the conversation of the task `id` into a new task, up to but without the message of
    /// the person number `keep` (counted from 0), and returns the id of the new one. The old task
    /// stays as it is.
    ///
    /// Each entry keeps its label. Questions, their answers and what undo needs are not copied, so
    /// nothing in the copy is approved and it can take no change back. An answer whose calls have
    /// no result is left out, so that continuing the copy runs nothing of the old task.
    pub fn branch_task(&self, id: &str, keep: usize) -> Result<String, StoreError> {
        let mut conn = self.connect()?;
        chain::verify(&conn, None)?;
        let rows = chain::rows(&conn, Some(id), chain::RECORD).map_err(db_error)?;
        let records: Vec<Record> = rows
            .iter()
            .map(|row| serde_json::from_slice(&row.payload).map_err(|_| StoreError::Damaged { seq: row.seq }))
            .collect::<Result<_, _>>()?;
        if records.is_empty() {
            return Err(StoreError::NoSuchTask);
        }
        let said = records.iter().enumerate().filter(|(_, record)| matches!(record, Record::UserInput { .. }));
        let cut = said.map(|(index, _)| index).nth(keep).unwrap_or(records.len());
        // Over everything up to the cut, also what is left out: a label never gets better.
        let label = rows.iter().take(cut).fold(Label::EMPTY, |label, row| label.join(row.label));
        let end = answered(records.get(..cut).unwrap_or_default());

        let mut copy = self.new_task()?;
        let task = copy.task_id().map(str::to_owned).ok_or(StoreError::NoSuchTask)?;
        for (row, record) in rows.iter().zip(&records).take(end) {
            if !matches!(record, Record::Asked { .. } | Record::Answered { .. } | Record::Undone { .. }) {
                // The bytes as they were written, secrets already cut out.
                chain::append(&mut conn, &task, chain::RECORD, row.label, &row.payload).map_err(db_error)?;
            }
        }
        // Over, so that nothing is resumed by itself.
        copy.append(Record::TaskFinished { exit: Exit::Done }, label)
            .map_err(|error| StoreError::Io(std::io::Error::other(error)))?;
        Ok(task)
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

    /// Takes back the newest effect in `folder` that can be undone. With `force`, files that changed
    /// since are saved first and then restored too.
    pub fn undo_last(&self, folder: &Path, force: bool) -> Result<UndoReport, StoreError> {
        let folder = folder.canonicalize()?;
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
            if *found.workspace() != folder {
                continue;
            }
            // A running task would take the restored files for changes of its own command.
            let _lock = locks::hold_folder(&self.folder.join("run"), &folder)?.ok_or(StoreError::FolderBusy)?;
            let set = match found {
                Found::Changes(set) => set,
                // Only compared: without `force` nothing may be touched.
                Found::Interrupted(listed) => {
                    let damaged = StoreError::Damaged { seq };
                    let snapshot = listing::unpack(Some(&conn), listed).ok_or(damaged)?;
                    snapshot::look(Some(&self.folder), &snapshot).1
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
            let snapshot: listing::Listed =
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
        let (mut not_restored, mut left_alone) = (Vec::new(), Vec::new());
        for change in &set.changes {
            // Git's own files are never touched after an interruption: the command could not write
            // them, so whoever did was the user.
            if set.unsure && snapshot::is_control(&change.path) {
                if !matches!(change.after, Some(snapshot::Kind::Folder { .. })) {
                    left_alone.push(change.path.clone());
                }
                continue;
            }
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
        // What a command's time window holds may be the person's work as much as the command's.
        let in_the_way: Vec<String> =
            if set.exact { Vec::new() } else { pending.iter().map(|change| change.path.clone()).collect() };
        // An effect of which nothing can be restored is still named, not skipped.
        if pending.is_empty() {
            let empty = not_restored.is_empty() && left_alone.is_empty();
            let (restored, removed, moved_aside, kept_in) = Default::default();
            let report = UndoReport { restored, removed, not_restored, left_alone, moved_aside, kept_in };
            return Ok((!empty).then_some(report));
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
        drifted.sort();
        drifted.dedup();
        if !force && !drifted.is_empty() {
            return Err(StoreError::ChangedSince(drifted));
        }
        // Copied before anything is touched: when a copy cannot be made, nothing is undone.
        drifted.extend(in_the_way);
        drifted.sort();
        drifted.dedup();
        let (moved_aside, kept_in) = self.keep(set, &drifted)?;
        let (restored, removed, left) = snapshot::restore(root, &pending, blobs);
        not_restored.extend(left);
        Ok(Some(UndoReport { restored, removed, not_restored, left_alone, moved_aside, kept_in }))
    }

    /// Copies what undo is about to overwrite or remove to `saved/<effect>/`, and says what and where.
    fn keep(&self, set: &ChangeSet, paths: &[String]) -> Result<(Vec<String>, Option<PathBuf>), StoreError> {
        let mut kept = Vec::new();
        let folder = self.folder.join("saved").join(set.intent_seq.to_string());
        for path in paths {
            let from = set.workspace.join(path);
            let Ok(meta) = fs::symlink_metadata(&from) else { continue };
            if !meta.is_file() && !meta.is_symlink() {
                continue;
            }
            let to = snapshot::free_name(&folder.join(path));
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent)?;
            }
            if meta.is_file() {
                reflink_copy::reflink_or_copy(&from, &to)?;
            } else {
                // Where the link pointed, as text: a copy of the link would be followed by accident.
                fs::write(&to, format!("link to {}", fs::read_link(&from)?.display()))?;
            }
            set_mode(&to, 0o600)?;
            kept.push(path.clone());
        }
        let folder = (!kept.is_empty()).then_some(folder);
        Ok((kept, folder))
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

/// How many of the records can be copied: all, unless the last answer of the model asked for tools
/// and not every call has its result.
fn answered(records: &[Record]) -> usize {
    let asks = |record: &Record| match record {
        Record::ModelAnswer { completion } if completion.stop == Stop::ToolUse => Some(calls(&completion.blocks).len()),
        Record::ModelAnswer { .. } | Record::Summary { .. } => Some(0),
        _ => None,
    };
    let last = records.iter().enumerate().rev().find_map(|(index, record)| Some((index, asks(record)?)));
    let Some((index, wanted)) = last else { return records.len() };
    let results = records.iter().skip(index).filter(|record| matches!(record, Record::Result { .. })).count();
    if results < wanted { index } else { records.len() }
}

/// Records with their task and time, oldest first.
fn entries(conn: &Connection, task: Option<&str>) -> Result<Vec<(String, u64, Entry)>, StoreError> {
    chain::rows(conn, task, chain::RECORD)
        .map_err(db_error)?
        .into_iter()
        .map(|row| {
            let record = serde_json::from_slice(&row.payload).map_err(|_| StoreError::Damaged { seq: row.seq })?;
            Ok((row.task, row.ts, Entry { seq: row.seq, label: row.label, record }))
        })
        .collect()
}
