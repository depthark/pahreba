//! Journal records, events for the user interface and exit codes.

use serde::{Deserialize, Serialize};

use crate::{
    effect::{Answer, ApprovalRequest, DenyReason, Effect},
    model::{Block, Completion},
    notice::{Failure, Notice},
};

/// Content of one journal entry. Stored with a label, a sequence number and the hash chain.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Record {
    TaskStarted {
        workspace: String,
        provider: String,
        model: String,
    },
    UserInput {
        text: String,
    },
    ModelAnswer {
        completion: Completion,
    },
    Denied {
        call_id: String,
        effect: Effect,
        reason: DenyReason,
    },
    Asked {
        call_id: String,
        request: ApprovalRequest,
    },
    Answered {
        call_id: String,
        answer: Answer,
    },
    /// Written durably before the effect.
    Intent {
        call_id: String,
        effect: Effect,
    },
    /// Written after the effect. An intent without a result means a crash.
    Result {
        call_id: String,
        block: Block,
    },
    /// Recovery could not find out whether the effect happened.
    ResultUnknown {
        call_id: String,
    },
    Summary {
        text: String,
    },
    Undone {
        intent_seq: u64,
    },
    TaskFinished {
        exit: Exit,
    },
}

/// Exit code of `pahreba`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum Exit {
    Done = 0,
    Error = 1,
    AwaitingApproval = 2,
    Denied = 3,
    Usage = 64,
    Interrupted = 130,
}

/// One line of `--json` output. Fields may be added within version 1.
#[derive(Clone, Debug, Serialize)]
pub struct Envelope<'a> {
    pub v: u32,
    pub seq: u64,
    pub task: &'a str,
    #[serde(flatten)]
    pub event: &'a UiEvent,
}

/// What the core tells the user interface.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UiEvent {
    Started {
        workspace: String,
        model: String,
    },
    /// A piece of the answer, as it arrives. The interface collects it into sentences.
    Text {
        text: String,
    },
    ToolStarted {
        effect: Effect,
    },
    ToolFinished {
        effect: Effect,
        ok: bool,
    },
    Denied {
        effect: Effect,
        reason: DenyReason,
    },
    ApprovalNeeded {
        request: ApprovalRequest,
    },
    /// Facts about the finished task: files that start by themselves, effects without undo.
    Notice {
        /// English, for scripts.
        text: String,
        notice: Notice,
    },
    Error {
        /// English, for scripts.
        message: String,
        failure: Failure,
    },
    Finished {
        exit: Exit,
    },
}

impl From<Notice> for UiEvent {
    fn from(notice: Notice) -> Self {
        Self::Notice { text: notice.to_string(), notice }
    }
}

impl From<Failure> for UiEvent {
    fn from(failure: Failure) -> Self {
        Self::Error { message: failure.to_string(), failure }
    }
}
