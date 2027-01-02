//! `session/update` of the agent turned into events of the session, within limits.

use std::collections::HashMap;

use serde_json::Value;
use stayput_contracts::{SessionEvent, session::GuestStep};

use crate::clean;

/// Limits of one turn: the history of a session is saved, so a flood must end somewhere.
const MAX_EVENTS: usize = 20_000;
const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_TOOLS: usize = 500;
const MAX_TEXT: usize = 64 * 1024;
const MAX_OUTPUT: usize = 16 * 1024;
const MAX_TITLE: usize = 300;
/// What is kept of a tool call, to show it when the agent asks for permission.
const MAX_INPUT: usize = 16 * 1024;

#[derive(Clone, Debug, Default)]
pub(crate) struct Tool {
    pub(crate) title: String,
    pub(crate) kind: String,
    title_cut: bool,
    /// Files, input and content, for a question. Kept apart: an update that brings one of them
    /// must not push out the others.
    parts: [Part; 3],
    started: bool,
    ended: bool,
    output: Option<String>,
}

/// A text and whether it was cut.
type Part = (String, bool);

impl Tool {
    /// Files and input first: they must not be pushed out by long content. The flag says that
    /// something is missing, also in the title.
    pub(crate) fn detail(&self) -> (String, bool) {
        let all: String = self.parts.iter().map(|(text, _)| text.as_str()).collect();
        let (all, cut) = clean::text_cut(&all, MAX_INPUT);
        (all, cut || self.title_cut || self.parts.iter().any(|(_, cut)| *cut))
    }
}

/// What an update changes besides the events.
#[derive(Debug, Default)]
pub(crate) struct Change {
    pub(crate) events: Vec<SessionEvent>,
    pub(crate) title: Option<String>,
    pub(crate) model: Option<String>,
}

#[derive(Default)]
pub(crate) struct Updates {
    tools: HashMap<String, Tool>,
    events: usize,
    bytes: usize,
    full: bool,
}

pub(crate) fn string<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key)?.as_str()
}

fn list<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    value.get(key).and_then(Value::as_array).into_iter().flatten()
}

/// The text of the tool call's content: text blocks and diffs.
fn content_text(update: &Value) -> Option<String> {
    let mut all = String::new();
    for item in list(update, "content") {
        let part = match string(item, "type") {
            Some("content") => item.get("content").and_then(|block| string(block, "text")).map(str::to_owned),
            Some("diff") => Some(format!(
                "diff of {}:\n{}",
                string(item, "path").unwrap_or("?"),
                string(item, "newText").unwrap_or_default()
            )),
            _ => None,
        };
        let Some(part) = part else { continue };
        if !all.is_empty() {
            all.push('\n');
        }
        all.push_str(&part);
        if all.len() > MAX_INPUT {
            break;
        }
    }
    (!all.is_empty()).then_some(all)
}

/// The files, the input and the content that this update brings.
fn parts(update: &Value) -> [Option<Part>; 3] {
    let files: String = list(update, "locations")
        .filter_map(|place| string(place, "path"))
        .map(|path| format!("file: {path}\n"))
        .collect();
    let input = update.get("rawInput").filter(|input| !input.is_null()).map(|input| format!("input: {input}\n"));
    [(!files.is_empty()).then_some(files), input, content_text(update)]
        .map(|part| part.map(|text| clean::text_cut(&text, MAX_INPUT)))
}

impl Updates {
    pub(crate) fn new_turn(&mut self) {
        *self = Self::default();
    }

    /// Takes in a `tool_call`, a `tool_call_update` or the `toolCall` of a permission request.
    pub(crate) fn tool(&mut self, update: &Value) -> Option<(String, Tool)> {
        let id = clean::line(string(update, "toolCallId")?, MAX_TITLE);
        if !self.tools.contains_key(&id) && self.tools.len() >= MAX_TOOLS {
            return None;
        }
        let tool = self.tools.entry(id.clone()).or_default();
        if let Some(title) = string(update, "title") {
            (tool.title, tool.title_cut) = clean::text_cut(&title.replace(['\n', '\r', '\t'], " "), MAX_TITLE);
        }
        if let Some(kind) = string(update, "kind") {
            tool.kind = clean::line(kind, 40);
        }
        for (kept, new) in tool.parts.iter_mut().zip(parts(update)) {
            if let Some(new) = new {
                *kept = new;
            }
        }
        Some((id, tool.clone()))
    }

    fn tool_events(&mut self, update: &Value) -> Vec<SessionEvent> {
        let Some((id, _)) = self.tool(update) else { return Vec::new() };
        let Some(tool) = self.tools.get_mut(&id) else { return Vec::new() };
        if let Some(output) = content_text(update) {
            tool.output = Some(clean::text(&output, MAX_OUTPUT));
        }
        let mut events = Vec::new();
        let event = |step, output| SessionEvent::GuestTool { id: id.clone(), title: tool.title.clone(), step, output };
        if !tool.started {
            tool.started = true;
            events.push(event(GuestStep::Started, None));
        }
        let end = match string(update, "status") {
            Some("completed") => Some(GuestStep::Done),
            Some("failed") => Some(GuestStep::Failed),
            _ => None,
        };
        if let Some(step) = end.filter(|_| !tool.ended) {
            tool.ended = true;
            events.push(event(step, tool.output.take()));
        }
        events
    }

    /// Tool calls that never ended: the turn is over, so they will not.
    pub(crate) fn unfinished(&mut self) -> Vec<SessionEvent> {
        let open = self.tools.iter_mut().filter(|(_, tool)| tool.started && !tool.ended);
        open.map(|(id, tool)| {
            tool.ended = true;
            SessionEvent::GuestTool { id: id.clone(), title: tool.title.clone(), step: GuestStep::Failed, output: None }
        })
        .collect()
    }

    /// Unknown kinds of update are ignored.
    pub(crate) fn take(&mut self, update: &Value) -> Change {
        let mut change = Change::default();
        let chunk = |thought| {
            let raw = update.get("content").and_then(|block| string(block, "text"))?;
            (!raw.is_empty()).then(|| SessionEvent::GuestText { text: clean::text(raw, MAX_TEXT), thought })
        };
        match string(update, "sessionUpdate").unwrap_or_default() {
            "agent_message_chunk" => change.events.extend(chunk(false)),
            "agent_thought_chunk" => change.events.extend(chunk(true)),
            "tool_call" | "tool_call_update" => change.events = self.tool_events(update),
            "plan" => change.events.extend(plan(update)),
            "session_info_update" => {
                change.title = string(update, "title").map(|title| clean::line(title, MAX_TITLE));
                change.events.extend(change.title.clone().map(|title| SessionEvent::Title { title }));
            }
            "config_option_update" => change.model = model(update),
            _ => {}
        }
        change.events = self.within_limits(change.events);
        change
    }

    fn within_limits(&mut self, events: Vec<SessionEvent>) -> Vec<SessionEvent> {
        let mut kept = Vec::new();
        for event in events {
            let size = match &event {
                SessionEvent::GuestText { text, .. } => text.len(),
                SessionEvent::GuestTool { output, title, .. } => title.len() + output.as_ref().map_or(0, String::len),
                _ => MAX_TITLE,
            };
            self.events += 1;
            self.bytes += size;
            if self.events <= MAX_EVENTS && self.bytes <= MAX_BYTES {
                kept.push(event);
            } else if !self.full {
                self.full = true;
                let text = "[Stayput: the agent sent too much; the rest of this turn is not shown]".to_owned();
                kept.push(SessionEvent::GuestText { text, thought: false });
            }
        }
        kept
    }
}

fn plan(update: &Value) -> Option<SessionEvent> {
    let mut text = String::from("Plan:\n");
    for entry in list(update, "entries").take(100) {
        let status = string(entry, "status").unwrap_or("pending");
        let content = string(entry, "content").unwrap_or_default();
        text.push_str(&format!("- [{}] {}\n", clean::line(status, 20), clean::line(content, MAX_TITLE)));
    }
    Some(SessionEvent::GuestText { text, thought: false })
}

/// The current value of the option of category `model`.
pub(crate) fn model(value: &Value) -> Option<String> {
    let option = list(value, "configOptions").find(|option| string(option, "category") == Some("model"))?;
    Some(clean::line(string(option, "currentValue")?, 100))
}

/// `(kind, optionId)` of each option of a permission request.
pub(crate) fn list_options(params: &Value) -> impl Iterator<Item = (&str, &str)> {
    list(params, "options").filter_map(|option| Some((string(option, "kind")?, string(option, "optionId")?)))
}
