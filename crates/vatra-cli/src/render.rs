//! Prints events as lines. Never moves the cursor or rewrites a line (decision 0010).
#![allow(clippy::print_stdout, clippy::print_stderr, reason = "the only place that prints")]

use vatra_contracts::{ApprovalRequest, Effect, UiEvent};

use crate::safe::safe;

#[derive(Default)]
pub struct Renderer {
    pending: String,
}

pub fn complain(message: &str) {
    eprintln!("Error: {}", safe(message, false));
}

impl Renderer {
    pub fn show(&mut self, event: &UiEvent) {
        if let UiEvent::Text { text } = event {
            self.pending.push_str(text);
            // Whole lines only, so that a screen reader does not read single tokens.
            while let Some(end) = self.pending.find('\n') {
                let line: String = self.pending.drain(..=end).collect();
                println!("{}", safe(line.trim_end(), false));
            }
            return;
        }
        if !self.pending.is_empty() {
            println!("{}", safe(&std::mem::take(&mut self.pending), false));
        }
        match event {
            UiEvent::Text { .. } | UiEvent::Finished { .. } | UiEvent::ToolFinished { ok: true, .. } => {}
            UiEvent::Started { model, .. } => eprintln!("Model: {}", safe(model, false)),
            UiEvent::ToolStarted { effect } => eprintln!("{}", describe(effect)),
            UiEvent::ToolFinished { effect, ok: false } => eprintln!("Failed: {}", describe(effect)),
            UiEvent::Denied { effect, reason } => eprintln!("Denied: {}. Reason: {reason}.", describe(effect)),
            UiEvent::ApprovalNeeded { request } => approval(request),
            UiEvent::Notice { text } => eprintln!("Note: {}", safe(text, false)),
            UiEvent::Error { message } => complain(message),
        }
    }
}

fn approval(request: &ApprovalRequest) {
    eprintln!("Approval needed. {}", describe(&request.effect));
    eprintln!("Can be undone: {}", if request.reversible { "yes" } else { "no" });
    eprintln!("Foreign content was read in this task: {}", if request.tainted { "yes" } else { "no" });
    eprintln!("Nobody can approve here yet. The task stopped and nothing was done.");
}

fn describe(effect: &Effect) -> String {
    match effect {
        Effect::Read { target } => format!("Read {}", safe(&target.shown, false)),
        Effect::Search { target } => format!("Search {}", safe(&target.shown, false)),
        Effect::Edit { target, added, removed, .. } => {
            format!("Edit {}, lines added: {added}, removed: {removed}", safe(&target.shown, false))
        }
        Effect::Run { command, .. } => format!("Run {}", safe(command, false)),
        Effect::Fetch { url } => format!("Open {}", safe(url.as_str(), false)),
        Effect::Send { to, bytes } => format!("Send {bytes} bytes to {}", safe(to, false)),
        Effect::Unknown { tool } => format!("Use unknown tool {}", safe(tool, false)),
    }
}
