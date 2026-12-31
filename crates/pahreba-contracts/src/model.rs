//! Messages and the model interface.

use std::{future::Future, pin::Pin};

use serde::{Deserialize, Serialize};

use crate::tool::ToolSpec;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    User,
    Assistant,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "block", rename_all = "snake_case")]
pub enum Block {
    Text {
        text: String,
    },
    /// `args_json` is the model's raw text. It is not validated yet.
    ToolCall {
        id: String,
        name: String,
        args_json: String,
    },
    ToolResult {
        call_id: String,
        content: String,
        is_error: bool,
    },
    /// Provider data that has to be sent back byte for byte, such as thinking blocks. `raw_json` is
    /// a string because serde cannot keep raw JSON inside tagged enums.
    Opaque {
        provider: String,
        raw_json: String,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Copy, Debug)]
pub struct ModelRequest<'a> {
    pub system: &'a str,
    pub tools: &'a [ToolSpec],
    pub messages: &'a [Message],
    pub max_output: u32,
}

/// Shown while the model works. The history is built only from [`Completion::blocks`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StreamEvent {
    Text(String),
    Thinking(String),
    ToolCallStarted { name: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stop {
    EndTurn,
    ToolUse,
    MaxOutput,
    Refusal,
    Other(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    /// Without cached tokens.
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output: u64,
}

/// A number together with how we know it. Printed with different words for each case.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Figure {
    ReportedByEngine { value: f64 },
    MeasuredByPahreba { value: f64 },
    Estimated { value: f64, basis: String },
    NotAvailable,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Timing {
    pub wall_ms: u64,
    pub first_token_ms: u64,
    pub tokens_per_second: Figure,
}

/// A finished answer. An interrupted stream is a [`ModelError`], never a `Completion`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Completion {
    pub blocks: Vec<Block>,
    pub stop: Stop,
    pub usage: Option<Usage>,
    pub timing: Timing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Locality {
    ThisComputer,
    Cloud,
}

/// Result of the model exam. A model without an exam counts as `B` (decision 0009).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Grade {
    /// Several steps, all actions the Guard allows.
    A,
    /// One tool at a time, only actions that can be undone.
    B,
    /// Text only, no tools.
    C,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelInfo {
    pub provider: String,
    pub id: String,
    pub context_tokens: Option<u64>,
    pub locality: Locality,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ModelError {
    #[error("the model is not reachable: {0}")]
    Unreachable(String),
    #[error("the model is still loading")]
    Loading,
    #[error("the key was not accepted")]
    Unauthorized,
    #[error("the conversation is too long for this model")]
    ContextTooLong,
    #[error("too many requests, try again in {retry_after_s:?} s")]
    Busy { retry_after_s: Option<u64> },
    #[error("the answer was cut off")]
    Interrupted,
    #[error("the model stopped responding or kept repeating itself")]
    Stuck,
    #[error("the answer could not be read: {0}")]
    Protocol(String),
}

pub type ModelFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, ModelError>> + 'a>>;

/// Dropping a returned future cancels the request.
pub trait Model {
    fn info(&self) -> ModelFuture<'_, ModelInfo>;

    /// Exact size of a request, `None` when the engine cannot tell.
    fn count_tokens<'a>(&'a self, request: ModelRequest<'a>) -> ModelFuture<'a, Option<u64>>;

    fn complete<'a>(
        &'a self,
        request: ModelRequest<'a>,
        on_event: &'a mut dyn FnMut(StreamEvent),
    ) -> ModelFuture<'a, Completion>;
}
