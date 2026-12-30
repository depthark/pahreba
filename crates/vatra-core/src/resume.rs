//! Rebuilding a task from its journal. Labels come from the entries and are never recomputed.

use vatra_contracts::{Answer, Block, Effect, Exit, Failure, Message, Record, Role, Stop};

use vatra_guard::runs_later;

use crate::agent::{Agent, Call, Task, calls, summary_message, user_message};

/// The last answer of the model and how far Vatra got with it.
struct Open {
    calls: Vec<Call>,
    stop: Stop,
    results: Vec<Block>,
    /// Entries from here on belong to the first call without a result.
    rest: usize,
}

impl Agent<'_> {
    /// `None` when the task was already over.
    pub(crate) async fn pick_up(&self, state: &mut Task<'_>) -> Result<Option<Exit>, Failure> {
        let entries = state.journal.entries().to_vec();
        let mut open: Option<Open> = None;
        let (mut started, mut over) = (false, false);
        for (index, entry) in entries.iter().enumerate() {
            state.label = state.label.join(entry.label);
            match &entry.record {
                Record::TaskStarted { workspace, .. } => {
                    if *workspace != self.workspace.root().to_string_lossy() {
                        return Err(Failure::OtherFolder { folder: workspace.clone() });
                    }
                    started = true;
                }
                Record::UserInput { text } => {
                    state.text.clone_from(text);
                    state.messages.push(user_message(text.clone()));
                }
                Record::ModelAnswer { completion } => {
                    close(state, open.take());
                    state.messages.push(Message { role: Role::Assistant, blocks: completion.blocks.clone() });
                    state.steps += 1;
                    state.output_tokens += completion.usage.map_or(0, |usage| usage.output);
                    let calls = calls(&completion.blocks);
                    let stop = completion.stop.clone();
                    open = Some(Open { calls, stop, results: Vec::new(), rest: index + 1 });
                    over = false;
                }
                Record::Result { block, .. } => {
                    if let Some(open) = &mut open {
                        open.results.push(block.clone());
                        open.rest = index + 1;
                    }
                }
                Record::Summary { text } => {
                    open = None;
                    state.messages = vec![summary_message(&state.text, text)];
                }
                Record::Intent { effect: Effect::Edit { target, .. }, .. } if runs_later(&target.shown) => {
                    state.runs_later.insert(target.shown.clone());
                }
                // Said before the first command of the task, not again.
                Record::Intent { effect: Effect::Run { .. }, .. } => state.said_ignored = true,
                Record::Answered { answer: Answer::Refused, .. } => state.refused = true,
                Record::TaskFinished { exit } => over = matches!(exit, Exit::Done | Exit::Denied),
                _ => {}
            }
        }
        if state.messages.is_empty() {
            return Err(Failure::NothingToContinue);
        }
        if over {
            return Ok(None);
        }
        state.label = state.label.join(self.specs_label());
        let info = self.announce(state, !started).await?;
        if let Some(open) = open {
            if open.stop != Stop::ToolUse || open.calls.is_empty() {
                return self.end(state, &open.stop).map(Some);
            }
            let rest = entries.get(open.rest..).unwrap_or_default();
            let rest = if open.results.len() < open.calls.len() { rest } else { &[] };
            if !self.act(state, &open.calls, open.results, rest)? {
                return Ok(Some(Exit::AwaitingApproval));
            }
        }
        self.steps(state, &info).await.map(Some)
    }
}

/// Adds the results of an answer that was fully handled.
fn close(state: &mut Task<'_>, open: Option<Open>) {
    if let Some(open) = open.filter(|open| !open.results.is_empty()) {
        state.messages.push(Message { role: Role::User, blocks: open.results });
    }
}
