//! Carrying out the tool calls of one answer: plan, Guard, journal, save, act, check.

use std::path::Path;

use serde_json::Value;
use stayput_contracts::{
    Answer, Block, DenyReason, Effect, Failure, Grade, Label, Message, Notice, Preview, Record, Role, Target,
    ToolOutput, UiEvent,
};
use stayput_guard::{Context, StopFlag, Verdict, decide, runs_later, user_urls};

use crate::{
    agent::{Agent, Call, Next, Task, fact},
    chain,
    files::{NEW_FILE, NEW_FOLDER, hash, hash_file, mode_of},
    journal::{Entry, Intent},
    snapshot::{self, Change, ChangeSet, Kind, Snapshot},
    tool::Tool,
};

/// Stands for the arguments of a call that the secret filter would have changed. Such a call is not
/// made: a file or a command must be as the model wrote it, or not at all.
pub(crate) const WITHHELD: &str = r#"{"withheld":"[secret removed by Stayput]"}"#;

const HOLDS_SECRET: &str = "Not done: the call holds something that looks like a secret, which Stayput neither writes \
                            down nor passes on. Do it without the value, for example read it from an environment \
                            variable or a file.";

/// What the model sees of one tool result.
const MAX_RESULT: usize = 8 * 1024;
/// The same call this many times in a row ends the task.
const MAX_REPEATS: u32 = 3;

impl Agent<'_> {
    /// Handles the calls that have no result yet; `trace` holds what the journal knows about the
    /// first of them. `false` means that the task has to wait for a person.
    pub(crate) fn act(
        &self,
        state: &mut Task<'_>,
        calls: &[Call],
        mut results: Vec<Block>,
        mut trace: &[Entry],
    ) -> Result<bool, Failure> {
        for (index, call) in calls.iter().enumerate().skip(results.len()) {
            self.check_stop()?;
            let executes = match self.grade {
                Grade::A => true,
                Grade::B => index == 0,
                Grade::C => false,
            };
            let next = if !executes {
                Next::Continue(fact(state.label, "Not run: this model may make one tool call per answer.".into(), true))
            } else if trace.is_empty() {
                state.count_repeats(call)?;
                self.call(state, call, None)?
            } else {
                self.recover(state, call, trace)?
            };
            trace = &[];
            let Next::Continue(output) = next else { return Ok(false) };
            // Cut after the search for secrets, so that none is split in two.
            let content = cap(&state.journal.redact(&output.text), MAX_RESULT);
            state.label = state.label.join(output.label);
            let block = Block::ToolResult { call_id: call.id.clone(), content, is_error: output.is_error };
            state.log(Record::Result { call_id: call.id.clone(), block: block.clone() })?;
            results.push(block);
        }
        state.messages.push(Message { role: Role::User, blocks: results });
        Ok(true)
    }

    /// One call from the start. `expected` is the effect of an interrupted call: nothing else may
    /// happen under its name.
    pub(crate) fn call(&self, state: &mut Task<'_>, call: &Call, expected: Option<&Effect>) -> Result<Next, Failure> {
        if call.args == WITHHELD {
            return Ok(Next::Continue(fact(state.label, HOLDS_SECRET.to_owned(), true)));
        }
        let tool = self.tools.iter().find(|tool| tool.spec().name == call.name);
        let (effect, payload, preview) = match tool {
            None => (Effect::Unknown { tool: call.name.clone() }, Vec::new(), Preview::default()),
            Some(tool) => {
                let plan = serde_json::from_str::<Value>(&call.args)
                    .map_err(|error| error.to_string())
                    .and_then(|args| tool.plan(args, self.workspace));
                match plan {
                    Ok(plan) => (plan.effect, plan.payload, plan.preview),
                    // The message can contain names of files, which strangers may have chosen.
                    Err(text) => return Ok(Next::Continue(ToolOutput { text, is_error: true, label: Label::FOREIGN })),
                }
            }
        };
        if expected.is_some_and(|expected| *expected != effect) {
            let text = "Stayput stopped during this edit and cannot repeat it exactly. Nothing was written.";
            state.notice(interrupted_edit(expected));
            return Ok(Next::Continue(fact(state.label, text.to_owned(), true)));
        }

        // What a person approves must be what is written or sent.
        if let Effect::Edit { after: content, .. } | Effect::Send { content, .. } = &effect
            && *content != hash(&payload)
        {
            return Err("a tool described its data wrongly".to_owned().into());
        }

        let urls = user_urls(&state.text);
        let context = Context { label: state.label, user_urls: &urls, grade: self.grade };
        let permit = match decide(&context, effect) {
            Verdict::Allow(permit) => permit,
            Verdict::Deny { effect, reason } => return state.denied(&call.id, effect, reason).map(Next::Continue),
            // A session would cut the secret out of the question, and nobody approves what is not shown.
            Verdict::Ask(_)
                if [&preview.removed, &preview.added].iter().any(|text| state.journal.redact(text) != **text) =>
            {
                return Ok(Next::Continue(fact(state.label, HOLDS_SECRET.to_owned(), true)));
            }
            Verdict::Ask(pending) => {
                let request = pending.request().clone();
                state.log(Record::Asked { call_id: call.id.clone(), request: request.clone() })?;
                (state.ui)(UiEvent::ApprovalNeeded { request: request.clone() });
                let asked = std::time::Instant::now();
                let (answer, permit) = pending.ask(state.approver, &preview);
                state.waited(asked.elapsed());
                // Stopped at the question: that is no answer, so it is asked again later.
                self.check_stop()?;
                state.log(Record::Answered { call_id: call.id.clone(), answer })?;
                match (answer, permit) {
                    (Answer::Approved, Some(permit)) => permit,
                    (Answer::Unavailable, _) => return Ok(Next::Wait),
                    _ => {
                        state.refused = true;
                        let refused = DenyReason::RefusedByUser;
                        return state.denied(&call.id, request.effect, refused).map(Next::Continue);
                    }
                }
            }
        };
        let Some(tool) = tool else { return Err("a permit for a tool that does not exist".to_owned().into()) };
        state.within(&self.limits)?;
        let intent = state.journal.begin(&call.id, permit, state.label).map_err(|error| error.to_string())?;
        self.carry_out(state, tool.as_ref(), intent, payload).map(Next::Continue)
    }

    fn carry_out(
        &self,
        state: &mut Task<'_>,
        tool: &dyn Tool,
        intent: Intent,
        payload: Vec<u8>,
    ) -> Result<ToolOutput, Failure> {
        let effect = intent.effect().clone();
        (state.ui)(UiEvent::ToolStarted { effect: effect.clone() });
        let output = match self.save(state, &effect, intent.seq()) {
            Err(error) => ToolOutput {
                text: format!("Not done: the files could not be saved for undo: {error}"),
                is_error: true,
                label: Label::FOREIGN,
            },
            Ok(snapshot) => {
                let seq = intent.seq();
                self.workspace.set_stop(&self.stop);
                let output = tool.execute(intent, payload, self.workspace);
                self.workspace.files_changed();
                if let Some(snapshot) = snapshot {
                    check(state, &snapshot, &self.stop)?;
                }
                withdraw(state, &effect, seq, output.is_error)?;
                output
            }
        };
        if let Effect::Edit { target, .. } = &effect
            && !output.is_error
            && later(target)
        {
            state.runs_later.insert(target.shown.clone());
        }
        (state.ui)(UiEvent::ToolFinished { effect, ok: !output.is_error });
        Ok(output)
    }

    /// Saves what the effect may change. A command gets a snapshot, which is compared afterwards.
    fn save(&self, state: &mut Task<'_>, effect: &Effect, seq: u64) -> Result<Option<Snapshot>, String> {
        let root = self.workspace.root();
        match effect {
            Effect::Run { undoable, .. } => {
                let folder = state.journal.folder();
                let known = state.journal.last_tree(root);
                let tree = snapshot::take(root, folder.as_deref(), &mut state.journal.blobs, *undoable, known.as_ref())
                    .map_err(|error| error.to_string())?;
                let snapshot = Snapshot { intent_seq: seq, workspace: root.to_path_buf(), tree };
                state.journal.note_snapshot(&snapshot).map_err(|error| error.to_string())?;
                if !state.said_ignored && snapshot::has_ignored(&snapshot.tree) {
                    state.said_ignored = true;
                    state.notice(Notice::IgnoredNotSaved);
                }
                Ok(Some(snapshot))
            }
            Effect::Edit { target, before, after, .. } => {
                let changes = self.edit_changes(state, target, *before, *after)?;
                let set = ChangeSet {
                    intent_seq: seq,
                    workspace: root.to_path_buf(),
                    changes,
                    units: Vec::new(),
                    unsure: false,
                    exact: true,
                };
                state.journal.note(chain::CHANGES, &set).map_err(|error| error.to_string())?;
                Ok(None)
            }
            _ => Ok(None),
        }
    }

    /// What an edit is going to change, written down before it happens.
    fn edit_changes(
        &self,
        state: &mut Task<'_>,
        target: &Target,
        before: Option<[u8; 32]>,
        after: [u8; 32],
    ) -> Result<Vec<Change>, String> {
        let change = |path: String, before, after| Change { path, before, after, ignored: false };
        let mut changes = Vec::new();
        let (old, mode) = match before {
            Some(expected) => {
                let saved = state.journal.blobs.save(&target.path).map_err(|error| error.to_string())?;
                if saved != expected {
                    return Err("the file changed since it was checked".to_owned());
                }
                let mode = mode_of(&std::fs::symlink_metadata(&target.path).map_err(|error| error.to_string())?);
                (Some(Kind::File { mode, hash: Some(saved) }), mode)
            }
            None => {
                let mut folder = String::new();
                let name = &target.shown;
                for part in name.split('/').take(name.split('/').count().saturating_sub(1)) {
                    folder = if folder.is_empty() { part.to_owned() } else { format!("{folder}/{part}") };
                    if !self.workspace.root().join(&folder).exists() {
                        changes.push(change(folder.clone(), None, Some(Kind::Folder { mode: NEW_FOLDER })));
                    }
                }
                (None, NEW_FILE)
            }
        };
        changes.push(change(target.shown.clone(), old, Some(Kind::File { mode, hash: Some(after) })));
        Ok(changes)
    }

    /// The call that may have been running when Stayput stopped (table in research/04-core.md).
    fn recover(&self, state: &mut Task<'_>, call: &Call, trace: &[Entry]) -> Result<Next, Failure> {
        let started = trace.iter().rev().find_map(|entry| match &entry.record {
            Record::Intent { effect, .. } => Some((entry.seq, effect.clone())),
            _ => None,
        });
        let Some((seq, effect)) = started else { return self.not_started(state, call, trace) };

        let undone = state
            .journal
            .entries()
            .iter()
            .any(|e| matches!(e.record, Record::Undone { intent_seq } if intent_seq == seq));
        if undone {
            return Ok(Next::Continue(fact(state.label, "The user undid this. It was not repeated.".into(), true)));
        }
        match &effect {
            Effect::Read { .. } | Effect::Search { .. } => self.call(state, call, None),
            Effect::Edit { target, before, after, .. } => {
                if let Some(parent) = target.path.parent() {
                    let _ = std::fs::remove_file(parent.join(crate::tools::temporary_name(seq)));
                }
                let now = hash_file(&target.path).ok();
                if now == Some(*after) {
                    let text = "The edit was applied before Stayput stopped.".to_owned();
                    Ok(Next::Continue(fact(state.label, text, false)))
                } else if now == *before {
                    self.call(state, call, Some(&effect))
                } else {
                    let text = "Stayput stopped during this edit and the file is different now. Nothing was written.";
                    state.notice(interrupted_edit(Some(&effect)));
                    Ok(Next::Continue(fact(state.label, text.to_owned(), true)))
                }
            }
            _ => self.unknown(state, call, seq, trace).map(Next::Continue),
        }
    }

    /// A command, or anything that leaves the computer, is never repeated.
    fn unknown(&self, state: &mut Task<'_>, call: &Call, seq: u64, trace: &[Entry]) -> Result<ToolOutput, Failure> {
        if !trace.iter().any(|entry| matches!(entry.record, Record::ResultUnknown { .. })) {
            state.log(Record::ResultUnknown { call_id: call.id.clone() })?;
        }
        let checked = state
            .journal
            .notes(chain::CHANGES)
            .map_err(|error| error.to_string())?
            .iter()
            .filter_map(|payload| serde_json::from_slice::<ChangeSet>(payload).ok())
            .any(|set| set.intent_seq == seq);
        // The command may have changed forbidden files before Stayput stopped.
        if !checked && let Some(snapshot) = state.journal.snapshot(seq).map_err(|error| error.to_string())? {
            look(state, &snapshot)?;
        }
        let text = "Stayput stopped while this was running, so its result is unknown. It was not run again.";
        state.notice(Notice::UnknownResult);
        Ok(fact(state.label, text.to_owned(), true))
    }

    /// Nothing happened yet. A refusal stays a refusal; a waiting approval is asked again.
    fn not_started(&self, state: &mut Task<'_>, call: &Call, trace: &[Entry]) -> Result<Next, Failure> {
        let decided = trace.iter().rev().find_map(|entry| match &entry.record {
            Record::Denied { reason, .. } => Some(*reason),
            _ => None,
        });
        if let Some(reason) = decided {
            return Ok(Next::Continue(fact(state.label, format!("Denied by Stayput: {reason}."), true)));
        }
        let answer = trace.iter().rev().find_map(|entry| match &entry.record {
            Record::Answered { answer, .. } => Some(*answer),
            _ => None,
        });
        let asked = trace.iter().rev().find_map(|entry| match &entry.record {
            Record::Asked { request, .. } => Some(request.effect.clone()),
            _ => None,
        });
        match (answer, asked) {
            (Some(Answer::Refused), Some(effect)) => {
                state.denied(&call.id, effect, DenyReason::RefusedByUser).map(Next::Continue)
            }
            _ => self.call(state, call, None),
        }
    }
}

fn interrupted_edit(effect: Option<&Effect>) -> Notice {
    let file = match effect {
        Some(Effect::Edit { target, .. }) => target.shown.clone(),
        _ => String::new(),
    };
    Notice::InterruptedEdit { file }
}

/// Does an edit of this file run code later, under either of its names?
pub(crate) fn later(target: &Target) -> bool {
    runs_later(&target.shown) || target.asked.as_deref().is_some_and(runs_later)
}

impl Task<'_> {
    fn count_repeats(&mut self, call: &Call) -> Result<(), Failure> {
        let (name, args, times) = &mut self.last_call;
        if *name == call.name && *args == call.args {
            *times += 1;
        } else {
            self.last_call = (call.name.clone(), call.args.clone(), 1);
        }
        if self.last_call.2 >= MAX_REPEATS { Err(Failure::Repeating) } else { Ok(()) }
    }
}

/// An edit that failed and left the file as it was changed nothing, so undo must not touch it.
fn withdraw(state: &mut Task<'_>, effect: &Effect, seq: u64, failed: bool) -> Result<(), Failure> {
    match effect {
        Effect::Edit { target, before, .. } if failed && hash_file(&target.path).ok() == *before => {
            state.log(Record::Undone { intent_seq: seq })
        }
        _ => Ok(()),
    }
}

/// After a command: take back what it was not allowed to change and keep the rest for undo.
fn check(state: &mut Task<'_>, snapshot: &Snapshot, stop: &StopFlag) -> Result<(), Failure> {
    let folder = state.journal.folder();
    let quarantine = folder.as_ref().map(|f| f.join("quarantine").join(snapshot.intent_seq.to_string()));
    let (done, set) = snapshot::settle(folder.as_deref(), snapshot, &state.journal.blobs, quarantine.as_deref(), stop);
    // Said before anything is written down: a full disk must not hide what happened.
    if !done.reverted.is_empty() {
        // Named only when something is there: on a full disk nothing may have been kept.
        let kept_in = quarantine.filter(|q| holds_a_file(q)).map(|q| q.display().to_string());
        state.notice(Notice::Reverted { files: done.reverted, kept_in });
    }
    if !done.stuck.is_empty() {
        not_reverted(state, &done.stuck);
    }
    record(state, &set)?;
    if !done.stuck.is_empty() {
        return Err("some forbidden changes could not be taken back".to_owned().into());
    }
    Ok(())
}

fn holds_a_file(folder: &Path) -> bool {
    std::fs::read_dir(folder).is_ok_and(|entries| {
        entries.flatten().any(|entry| !entry.file_type().is_ok_and(|kind| kind.is_dir()) || holds_a_file(&entry.path()))
    })
}

/// After an interruption: nothing is reverted, because the person may have made the changes.
fn look(state: &mut Task<'_>, snapshot: &Snapshot) -> Result<(), Failure> {
    let (listed, set) = snapshot::look(state.journal.folder().as_deref(), snapshot);
    record(state, &set)?;
    if !listed.is_empty() {
        not_reverted(state, &listed);
    }
    Ok(())
}

fn not_reverted(state: &mut Task<'_>, paths: &[String]) {
    let files = paths.iter().take(5).cloned().collect();
    state.notice(Notice::NotReverted { files, total: paths.len() as u64 });
}

/// Keeps the changes for undo and says what undo will not bring back.
fn record(state: &mut Task<'_>, set: &ChangeSet) -> Result<(), Failure> {
    state.journal.note(chain::CHANGES, set).map_err(|error| error.to_string())?;
    let later = set.changes.iter().filter(|change| change.after.is_some() && runs_later(&change.path));
    state.runs_later.extend(later.map(|change| change.path.clone()));
    let lost: Vec<&str> = set.changes.iter().filter(|c| !snapshot::restorable(c)).map(|c| c.path.as_str()).collect();
    if !lost.is_empty() {
        let files = lost.iter().take(5).map(|path| (*path).to_owned()).collect();
        state.notice(Notice::CannotUndo { files, total: lost.len() as u64 });
    }
    Ok(())
}

/// Keeps the start and the end of a long text.
fn cap(text: &str, most: usize) -> String {
    if text.len() <= most {
        return text.to_owned();
    }
    let mut head = most / 2;
    while !text.is_char_boundary(head) {
        head -= 1;
    }
    let mut tail = text.len() - most / 2;
    while !text.is_char_boundary(tail) {
        tail += 1;
    }
    format!(
        "{}\n[{} bytes left out. Ask for a smaller part.]\n{}",
        text.get(..head).unwrap_or_default(),
        tail - head,
        text.get(tail..).unwrap_or_default()
    )
}
