//! Sessions: work that goes on when nobody watches, and what is said over its socket.
//!
//! One JSON object per line in both directions. Every session is its own process (decision 0013).

use serde::{Deserialize, Serialize};

use crate::{
    effect::{Answer, ApprovalRequest, Preview},
    event::{Exit, UiEvent},
};

/// Version of the messages in this file. A session refuses a client with another version.
pub const PROTOCOL: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SessionKind {
    /// Pahreba's own agent. The only kind for which the Guard's promise holds.
    Task,
    /// Another agent, for example `pi`. It has its own loop.
    Guest { agent: String, sandboxed: bool },
    /// A shell of the person.
    Terminal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    /// Waits for the next message.
    Idle,
    Working,
    /// Waits for an approval or an answer.
    Blocked,
    Done,
    Error,
    /// The process is gone and did not say why: crash, restart of the computer.
    Lost,
}

impl SessionState {
    /// Is there still a process to talk to?
    #[must_use]
    pub fn is_live(self) -> bool {
        matches!(self, Self::Idle | Self::Working | Self::Blocked)
    }
}

/// What lists show. `title` was written by a program, so it is foreign text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SessionInfo {
    pub id: String,
    pub name: String,
    #[serde(flatten)]
    pub kind: SessionKind,
    pub state: SessionState,
    pub folder: String,
    /// Branch of the session's own Git worktree.
    pub branch: Option<String>,
    pub model: Option<String>,
    pub title: Option<String>,
    /// Task in the journal, for `undo` and for going on after a crash.
    pub task: Option<String>,
    /// How to start the same thing again after a crash. Offered, never done without the person.
    pub resume: Option<Vec<String>>,
    pub started_ms: u64,
    pub changed_ms: u64,
    pub exit: Option<Exit>,
}

/// A question for the person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "from", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant, reason = "a few questions exist at a time, and nearly all are of the large kind")]
pub enum Question {
    /// Built by the Guard from the effect.
    Guard { request: ApprovalRequest, preview: Preview },
    /// Written by a guest agent: foreign text, Pahreba cannot vouch for it.
    Guest { title: String, detail: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum GuestStep {
    Started,
    Done,
    Failed,
}

/// Something that happened. Saved with a number, except `Output` and `Screen`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SessionEvent {
    State {
        state: SessionState,
    },
    Renamed {
        name: String,
    },
    /// A message of the person.
    Said {
        text: String,
        /// The tag of the `Say` it came with.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        tag: Option<String>,
    },
    /// From Pahreba's own agent.
    Task {
        event: UiEvent,
    },
    /// A sentence of Pahreba itself, already in the person's language.
    Pahreba {
        text: String,
        error: bool,
    },
    /// From a guest agent. All of it is foreign text.
    GuestText {
        text: String,
        thought: bool,
    },
    GuestTool {
        id: String,
        title: String,
        step: GuestStep,
        output: Option<String>,
    },
    Ask {
        ask: u64,
        question: Question,
    },
    Answered {
        ask: u64,
        answer: Answer,
    },
    Title {
        title: String,
    },
    /// Bytes of a terminal in base64.
    Output {
        data: String,
    },
    /// The whole terminal for a client that has just come: bytes in base64 that draw it.
    Screen {
        cols: u16,
        rows: u16,
        data: String,
    },
    Ended {
        exit: Exit,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum When {
    /// Before the next step of the agent.
    #[default]
    Now,
    /// After the current work is finished.
    Later,
}

/// The longest tag of a message.
pub const MAX_TAG: usize = 64;

/// From a client to a session.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToSession {
    /// First message. `after` is the last number the client already has.
    Hello {
        v: u32,
        after: Option<u64>,
    },
    Say {
        text: String,
        when: When,
        /// Repeated in `Said`, so that a client knows its own message from another with the same words.
        /// At most [`MAX_TAG`] bytes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        tag: Option<String>,
    },
    /// Only for the question that is open. The first answer counts.
    Answer {
        ask: u64,
        answer: Answer,
    },
    /// Keys for a terminal, in base64.
    Type {
        data: String,
    },
    Resize {
        cols: u16,
        rows: u16,
    },
    Rename {
        name: String,
    },
    /// End the work. Going away without it leaves the session running.
    Stop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    #[error("the session speaks another version")]
    OtherVersion,
    #[error("this question is no longer open")]
    NotOpen,
    #[error("the message is not valid here")]
    BadMessage,
    #[error("the client was too slow")]
    TooSlow,
    #[error("too many clients show this session")]
    TooMany,
}

/// From a session to a client.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FromSession {
    Welcome {
        v: u32,
        info: Box<SessionInfo>,
    },
    /// `seq` is missing for events that are not saved.
    Event {
        seq: Option<u64>,
        at_ms: u64,
        event: Box<SessionEvent>,
    },
    /// Once: everything saved before the client came has been sent. What follows is happening now.
    Current,
    Refused {
        why: Refusal,
    },
}

/// What a session receives from its clients.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    Say { text: String, when: When, tag: Option<String> },
    Type(Vec<u8>),
    Resize { cols: u16, rows: u16 },
}

/// The side of a session that the running work sees. Implemented by `pahreba-host`, faked in tests.
pub trait Session: Send + Sync {
    fn emit(&self, event: SessionEvent);
    /// Blocks until a person answers. `Unavailable` only when the session is being stopped.
    fn ask(&self, question: Question) -> Answer;
    /// The next input. `None` after `wait`, or when the session is being stopped.
    fn next(&self, wait: std::time::Duration) -> Option<Input>;
    fn stopping(&self) -> bool;
    /// Changes what lists show: title, task, resume, model.
    fn update(&self, change: &mut dyn FnMut(&mut SessionInfo));
}

/// Work that a session runs: a task, a guest agent or a terminal.
pub trait Body {
    /// Draws the terminal for a client that has just come. `None` when there is no terminal.
    ///
    /// The session calls it while it holds its own lock. A body must therefore not hold the lock of its
    /// screen while it calls `emit`, and the function must not call the session.
    fn screen(&self) -> Option<Box<dyn Fn() -> SessionEvent + Send + Sync>> {
        None
    }
    fn run(self: Box<Self>, session: std::sync::Arc<dyn Session>) -> Exit;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_plain_json_with_a_type() {
        let text = serde_json::to_string(&ToSession::Say { text: "hi".into(), when: When::Now, tag: None }).unwrap();
        assert_eq!(text, r#"{"type":"say","text":"hi","when":"now"}"#);
        let ask = SessionEvent::Ask { ask: 1, question: Question::Guest { title: "t".into(), detail: "d".into() } };
        let text = serde_json::to_string(&FromSession::Event { seq: Some(1), at_ms: 2, event: Box::new(ask) }).unwrap();
        assert!(text.contains(r#""event":{"type":"ask","ask":1,"question":{"from":"guest""#), "{text}");
        assert!(matches!(serde_json::from_str(&text).unwrap(), FromSession::Event { seq: Some(1), .. }));
    }

    #[test]
    fn an_info_survives_the_file() {
        let info = SessionInfo {
            id: "a1".into(),
            name: "fix tests".into(),
            kind: SessionKind::Guest { agent: "pi".into(), sandboxed: true },
            state: SessionState::Blocked,
            folder: "/w".into(),
            branch: None,
            model: None,
            title: None,
            task: None,
            resume: None,
            started_ms: 1,
            changed_ms: 2,
            exit: None,
        };
        let text = serde_json::to_string(&info).unwrap();
        assert_eq!(serde_json::from_str::<SessionInfo>(&text).unwrap(), info);
    }
}
