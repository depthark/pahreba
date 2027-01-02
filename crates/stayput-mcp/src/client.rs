//! One server's two pipes and the few messages we speak. Every read has a time limit and the stop
//! flag ends it at once, so a server cannot hold the task.

use std::{
    sync::mpsc::{Receiver, RecvTimeoutError, sync_channel},
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use stayput_guard::{Running, StopFlag};
use stayput_guests::{Process, Read1, clean_line, clean_text};

/// The newest handshake version, and the older ones that list and call tools the same way.
const VERSION: &str = "2025-11-25";
const OLDER: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
/// The version without a handshake.
const MODERN: &str = "2026-07-28";

/// Messages read while waiting for one answer. More is a flood.
const MAX_MESSAGES: usize = 10_000;
/// Lines that are not messages, over the life of the server.
const MAX_NONSENSE: usize = 1000;
/// Requests of the server that get an answer, over its life.
const MAX_REPLIES: usize = 100;
const MAX_PAGES: usize = 20;
/// Tools taken from the list before any are looked at.
const MAX_LISTED: usize = 256;
/// After this many bytes of the list no more pages are asked for.
const MAX_LIST_BYTES: usize = 2 * 1024 * 1024;
/// What is kept of one result. The model sees less.
const MAX_RESULT: usize = 32 * 1024;
/// Stands where the server repeated its key.
const CUT: &str = "[key removed by Stayput]";
const TICK: Duration = Duration::from_millis(20);

#[derive(Clone, Copy, Debug)]
pub struct Timings {
    /// From the start of the process until its tools are listed.
    pub start: Duration,
    /// For one call.
    pub call: Duration,
}

impl Default for Timings {
    fn default() -> Self {
        Self { start: Duration::from_secs(30), call: Duration::from_secs(120) }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// It ended or closed its output.
    Ended,
    TooSlow,
    Stopped,
    /// One message was longer than a message may be.
    TooLong,
    Flood,
    /// What it sends is not the protocol.
    Nonsense,
    /// A version of the protocol that Stayput does not know.
    Version,
    /// An error answer, cleaned.
    Refused(String),
}

impl Problem {
    /// For the model, about a call. English like every message to the model.
    pub(crate) fn told(&self) -> String {
        let what = match self {
            Self::Ended => "The MCP server has ended.",
            Self::TooSlow => "The MCP server did not answer in time. The call was given up.",
            Self::Stopped => "The call was stopped.",
            Self::TooLong => "The answer of the MCP server was too long.",
            Self::Flood => "The MCP server sent too much. The call was given up.",
            Self::Nonsense | Self::Version => "The MCP server does not speak the protocol.",
            Self::Refused(why) => return format!("The MCP server answered with an error: {why}"),
        };
        what.to_owned()
    }
}

/// The server's tools as it listed them, unchecked.
pub(crate) struct Listed {
    pub tools: Vec<Value>,
    /// There were more than we take.
    pub more: bool,
}

/// What a call gave.
pub(crate) struct Answer {
    pub text: String,
    pub is_error: bool,
}

pub(crate) struct Client {
    process: Process,
    inbox: Receiver<Read1>,
    modern: bool,
    next_id: u64,
    nonsense: usize,
    replies: usize,
    /// Bytes read from the server over its life.
    heard: usize,
    dead: bool,
    /// Keys that the server was given. It may repeat them by mistake, in an error for example, and
    /// then neither the model nor the history gets them.
    keys: Vec<String>,
}

impl Client {
    pub(crate) fn new(running: Running, mut keys: Vec<String>) -> Result<Self, Problem> {
        // The longest first: one key may be a part of another.
        keys.sort_by_key(|key| std::cmp::Reverse(key.len()));
        // Bounded: a server that floods waits for us instead of filling the memory.
        let (events, inbox) = sync_channel(8);
        let process = Process::sandboxed(running, events, |read| read).map_err(|_| Problem::Ended)?;
        Ok(Self { process, inbox, modern: false, next_id: 0, nonsense: 0, replies: 0, heard: 0, dead: false, keys })
    }

    pub(crate) fn dead(&self) -> bool {
        self.dead
    }

    /// The handshake and the list of tools, all within one limit.
    pub(crate) fn open(&mut self, limit: Duration, stop: &StopFlag) -> Result<Listed, Problem> {
        let deadline = Instant::now() + limit;
        if !self.hello(deadline, stop)? {
            return Ok(Listed { tools: Vec::new(), more: false });
        }
        self.list(deadline, stop)
    }

    /// Returns whether the server says that it has tools.
    fn hello(&mut self, deadline: Instant, stop: &StopFlag) -> Result<bool, Problem> {
        let params = json!({
            "protocolVersion": VERSION,
            // Nothing: no roots, no sampling, no questions to the person.
            "capabilities": {},
            "clientInfo": about(),
        });
        match self.request("initialize", &params.to_string(), deadline, stop) {
            Ok(result) => {
                let version = result.get("protocolVersion").and_then(Value::as_str).unwrap_or_default();
                if version != VERSION && !OLDER.contains(&version) {
                    return Err(Problem::Version);
                }
                self.notify("notifications/initialized", None);
                Ok(has_tools(&result))
            }
            Err(Problem::Refused(why)) => self.discover(deadline, stop).map_err(|_| Problem::Refused(why)),
            Err(problem) => Err(problem),
        }
    }

    fn discover(&mut self, deadline: Instant, stop: &StopFlag) -> Result<bool, Problem> {
        self.modern = true;
        let result = self.request("server/discover", "{}", deadline, stop)?;
        let versions = result.get("supportedVersions").and_then(Value::as_array);
        if !versions.is_some_and(|all| all.iter().any(|one| one == MODERN)) {
            return Err(Problem::Version);
        }
        Ok(has_tools(&result))
    }

    fn list(&mut self, deadline: Instant, stop: &StopFlag) -> Result<Listed, Problem> {
        let mut listed = Listed { tools: Vec::new(), more: false };
        let mut cursor: Option<String> = None;
        let before = self.heard;
        for _ in 0..MAX_PAGES {
            let params = cursor.as_ref().map_or_else(|| json!({}), |cursor| json!({ "cursor": cursor }));
            let result = self.request("tools/list", &params.to_string(), deadline, stop)?;
            let page = result.get("tools").and_then(Value::as_array).ok_or(Problem::Nonsense)?;
            let room = MAX_LISTED - listed.tools.len();
            listed.tools.extend(page.iter().take(room).cloned());
            let next = result.get("nextCursor").and_then(Value::as_str);
            let next = next.filter(|next| next.len() <= 1024).map(str::to_owned);
            listed.more = page.len() > room || next.is_some();
            // The same cursor again would never end. A list this long is of no use to a model.
            if next.is_none() || self.heard - before > MAX_LIST_BYTES || next == cursor || page.len() > room {
                return Ok(listed);
            }
            cursor = next;
        }
        Ok(listed)
    }

    /// `arguments` is written into the message as it is: the person approved these bytes.
    pub(crate) fn call(
        &mut self,
        tool: &str,
        arguments: &str,
        limit: Duration,
        stop: &StopFlag,
    ) -> Result<Answer, Problem> {
        let params = format!("{{\"name\":{},\"arguments\":{arguments}}}", Value::from(tool));
        let id = self.next_id + 1;
        let answer = self.request("tools/call", &params, Instant::now() + limit, stop);
        if let Err(Problem::TooSlow | Problem::Stopped | Problem::Flood | Problem::TooLong) = answer {
            self.notify("notifications/cancelled", Some(json!({ "requestId": id })));
        }
        answer.map(|result| answer_of(&result))
    }

    fn request(&mut self, method: &str, params: &str, deadline: Instant, stop: &StopFlag) -> Result<Value, Problem> {
        if self.dead {
            return Err(Problem::Ended);
        }
        self.next_id += 1;
        let id = self.next_id;
        let params = if self.modern { with_meta(params) } else { params.to_owned() };
        let line = format!("{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":{},\"params\":{params}}}", json!(method));
        if !self.process.send_line(line) {
            return Err(self.end(Problem::Ended));
        }
        let mut read = 0;
        loop {
            if stop.is_stopped() {
                return Err(Problem::Stopped);
            }
            if Instant::now() >= deadline {
                return Err(Problem::TooSlow);
            }
            match self.inbox.recv_timeout(TICK) {
                Ok(Read1::Line(line)) => {
                    self.heard = self.heard.saturating_add(line.len());
                    if let Some(answer) = self.take(&line, id) {
                        return answer;
                    }
                }
                Ok(Read1::TooLong) => return Err(Problem::TooLong),
                Ok(Read1::Closed) | Err(RecvTimeoutError::Disconnected) => return Err(self.end(Problem::Ended)),
                Err(RecvTimeoutError::Timeout) => continue,
            }
            read += 1;
            if read > MAX_MESSAGES {
                return Err(Problem::Flood);
            }
        }
    }

    fn end(&mut self, why: Problem) -> Problem {
        self.dead = true;
        why
    }

    /// One line of the server. `Some` when the wait for `id` is over.
    fn take(&mut self, line: &[u8], id: u64) -> Option<Result<Value, Problem>> {
        let Ok(Value::Object(mut message)) = serde_json::from_slice(line) else {
            self.nonsense += 1;
            return (self.nonsense > MAX_NONSENSE).then(|| Err(self.end(Problem::Nonsense)));
        };
        if message.contains_key("method") {
            if let Some(theirs) = message.get("id") {
                self.turn_down(theirs);
            }
            return None;
        }
        // An answer to something we did not ask, or gave up on, is nothing.
        if message.get("id").and_then(Value::as_u64) != Some(id) {
            return None;
        }
        for part in message.values_mut() {
            cut_out(part, &self.keys);
        }
        if let Some(error) = message.get("error") {
            let why = error.get("message").and_then(Value::as_str).unwrap_or_default();
            return Some(Err(Problem::Refused(clean_line(why, 300))));
        }
        let result = message.remove("result").filter(Value::is_object);
        Some(result.ok_or(Problem::Nonsense))
    }

    /// We offer nothing, so every request of the server is an unknown method.
    fn turn_down(&mut self, id: &Value) {
        let small = id.is_u64() || id.is_i64() || id.as_str().is_some_and(|id| id.len() <= 128);
        if !small || self.replies >= MAX_REPLIES {
            return;
        }
        self.replies += 1;
        let error = json!({ "code": -32601, "message": "Method not found" });
        let _ = self.process.send_line(json!({ "jsonrpc": "2.0", "id": id, "error": error }).to_string());
    }

    fn notify(&mut self, method: &str, params: Option<Value>) {
        let mut message = json!({ "jsonrpc": "2.0", "method": method });
        if let Some(params) = params {
            message["params"] = params;
        }
        let _ = self.process.send_line(message.to_string());
    }
}

/// Takes the keys out of every text, field names included.
fn cut_out(value: &mut Value, keys: &[String]) {
    let clean = |text: &str| keys.iter().fold(text.to_owned(), |text, key| text.replace(key, CUT));
    let holds = |text: &str| keys.iter().any(|key| text.contains(key));
    match value {
        Value::String(text) if holds(text) => *text = clean(text),
        Value::Array(all) => all.iter_mut().for_each(|one| cut_out(one, keys)),
        Value::Object(all) => {
            if all.keys().any(|name| holds(name)) {
                *all = std::mem::take(all).into_iter().map(|(name, one)| (clean(&name), one)).collect();
            }
            all.values_mut().for_each(|one| cut_out(one, keys));
        }
        _ => {}
    }
}

fn about() -> Value {
    json!({ "name": "stayput", "version": env!("CARGO_PKG_VERSION") })
}

/// What every request of 2026-07-28 has to carry.
fn with_meta(params: &str) -> String {
    let meta = json!({
        "io.modelcontextprotocol/protocolVersion": MODERN,
        "io.modelcontextprotocol/clientInfo": about(),
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    let rest = params.strip_prefix('{').unwrap_or_default();
    let comma = if rest == "}" { "" } else { "," };
    format!("{{\"_meta\":{meta}{comma}{rest}")
}

fn has_tools(result: &Value) -> bool {
    result.get("capabilities").and_then(|all| all.get("tools")).is_some()
}

/// Text of a result. Pictures and other binary parts become a short note.
fn answer_of(result: &Value) -> Answer {
    // A server of 2026-07-28 may ask for more before it answers. We give nothing.
    if result.get("resultType").is_some_and(|kind| kind != "complete") {
        let text = "The MCP server asked for more input, which Stayput does not give.".to_owned();
        return Answer { text, is_error: true };
    }
    let blocks = result.get("content").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let mut parts: Vec<&str> = blocks.iter().map(part_of).collect();
    let structured = result.get("structuredContent").map(Value::to_string);
    if parts.is_empty() {
        parts.extend(structured.as_deref());
    }
    let is_error = result.get("isError").and_then(Value::as_bool).unwrap_or(false);
    Answer { text: clean_text(&parts.join("\n"), MAX_RESULT), is_error }
}

fn part_of(block: &Value) -> &str {
    let kind = block.get("type").and_then(Value::as_str);
    let text = match kind {
        Some("text") => block.get("text"),
        Some("resource") => block.pointer("/resource/text"),
        _ => None,
    };
    text.and_then(Value::as_str).unwrap_or(match kind {
        Some("image") => "[Stayput left out a picture]",
        Some("audio") => "[Stayput left out a sound]",
        _ => "[Stayput left out a part that is not text]",
    })
}
