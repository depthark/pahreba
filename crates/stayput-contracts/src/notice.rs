//! What Stayput says about a task, as codes. The interface words them; the English text is for
//! scripts and logs.

use serde::{Deserialize, Serialize};

use crate::model::ModelError;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum LimitKind {
    Steps,
    Time,
    OutputTokens,
}

/// Something the person should know. The task goes on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum Notice {
    #[error("the model is in the cloud: what Stayput reads is sent to {provider}")]
    CloudModel { provider: String },
    #[error("the provider has had too many requests; Stayput goes on by itself in {seconds} s")]
    WaitingForModel { seconds: u64 },
    #[error("80 percent of a limit is used: {limit:?}")]
    LimitNear { limit: LimitKind },
    #[error("Stayput stopped during an edit before; nothing was written now: {file}")]
    InterruptedEdit { file: String },
    #[error("Stayput stopped while a command was running before; it was not run again")]
    UnknownResult,
    #[error("changes to files that other programs run by themselves were taken back: {}", files.join(", "))]
    Reverted { files: Vec<String>, kept_in: Option<String> },
    /// `files` holds the first few of `total`.
    #[error("{total} changes cannot be undone, for example: {}", files.join(", "))]
    CannotUndo { files: Vec<String>, total: u64 },
    /// Said at the end. `files` holds the first few of `total`.
    /// Forbidden changes, or files Stayput could not look at, that are still as a command left them.
    /// `files` holds the first few of `total`.
    #[error("{total} changes were not taken back, for example: {}", files.join(", "))]
    NotReverted { files: Vec<String>, total: u64 },
    #[error("files that git ignores are not saved, so changes to them cannot be undone")]
    IgnoredNotSaved,
    #[error("this task changed {total} files that run code when you build, install or open the project: {}", files.join(", "))]
    RunsLater { files: Vec<String>, total: u64 },
}

/// Why a task ended without an answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum Failure {
    /// The person stopped the task. Not an error, but it ends the work the same way.
    #[error("stopped")]
    Stopped,
    #[error("the task reached its limit: {limit:?}")]
    LimitReached { limit: LimitKind },
    #[error("the model keeps asking for the same thing")]
    Repeating,
    #[error("the answer is longer than the limit")]
    AnswerTooLong,
    #[error("the model refused the task")]
    ModelRefused,
    #[error("the model ended without an answer")]
    NoAnswer,
    #[error("the conversation is too long and the model could not summarize it")]
    CannotSummarize,
    #[error("nothing may be sent to a model while a secret is in the conversation")]
    SecretInContext,
    #[error("this task is already finished")]
    AlreadyFinished,
    #[error("this task belongs to the folder {folder}; continue it there")]
    OtherFolder { folder: String },
    /// Two tasks in one folder would take each other's changes for forbidden ones.
    #[error("another task is working in this folder")]
    FolderBusy,
    #[error("there is nothing to continue in this task")]
    NothingToContinue,
    #[error("{error}")]
    Model { error: ModelError },
    #[error("{detail}")]
    Other { detail: String },
}

impl Failure {
    /// Changes the text that came from outside, for example to cut out secrets.
    #[must_use]
    pub fn map_text(self, change: impl Fn(&str) -> String) -> Self {
        match self {
            Self::Other { detail } => Self::Other { detail: change(&detail) },
            Self::Model { error: ModelError::Unreachable(text) } => {
                Self::Model { error: ModelError::Unreachable(change(&text)) }
            }
            Self::Model { error: ModelError::Protocol(text) } => {
                Self::Model { error: ModelError::Protocol(change(&text)) }
            }
            other => other,
        }
    }
}

impl From<ModelError> for Failure {
    fn from(error: ModelError) -> Self {
        Self::Model { error }
    }
}

impl From<String> for Failure {
    fn from(detail: String) -> Self {
        Self::Other { detail }
    }
}
