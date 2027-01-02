//! What the window, the phone and the browser say to the gateway. One JSON object per WebSocket message.
//!
//! The gateway holds no work. It finds sessions, passes messages on and answers questions about files.

use serde::{Deserialize, Serialize};

use crate::session::{FromSession, SessionInfo, ToSession};

/// Version of the messages in this file.
pub const GATEWAY: u32 = 1;

/// What a paired client may do. Each right includes the ones before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Right {
    Read,
    /// Start, write to and stop sessions.
    Work,
    /// Answer questions of the Guard and use terminals, because a shell can do all the person can.
    /// Never given to a program that acts for an agent.
    Approve,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Start {
    Task { text: String, model: Option<String> },
    Guest { agent: String, text: Option<String> },
    Terminal { cols: u16, rows: u16 },
}

/// Questions about a folder of a session. Paths are relative to it and never leave it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "query", rename_all = "snake_case")]
pub enum Query {
    /// Changes since the last commit, as a unified diff.
    Changes {
        session: String,
    },
    Tree {
        session: String,
        path: String,
    },
    File {
        session: String,
        path: String,
    },
    /// Folders in which sessions were started before.
    Folders,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum Reply {
    Changes { diff: String, cut: bool },
    Tree { entries: Vec<TreeEntry> },
    File { text: Option<String>, bytes: u64, cut: bool },
    Folders { folders: Vec<String> },
    Started { session: String },
    Failed { code: GatewayError, detail: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct TreeEntry {
    pub name: String,
    pub folder: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum GatewayError {
    #[error("this device is not paired, or it was removed")]
    NotPaired,
    #[error("this device may not do that")]
    NotAllowed,
    #[error("the client speaks another version")]
    OtherVersion,
    #[error("there is no such session")]
    NoSession,
    #[error("the file is closed because it may contain secrets")]
    SecretFile,
    #[error("the folder cannot be used")]
    BadFolder,
    #[error("the message is not valid")]
    BadMessage,
    #[error("it failed")]
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToGateway {
    /// First message. The token never travels in an address.
    Enter {
        v: u32,
        token: String,
    },
    /// Show a session. `after` is the last number the client already has.
    Attach {
        session: String,
        after: Option<u64>,
    },
    /// Stop showing it. The session goes on.
    Detach {
        session: String,
    },
    Send {
        session: String,
        message: ToSession,
    },
    Start {
        request: u64,
        what: Start,
        folder: String,
        name: Option<String>,
        worktree: bool,
    },
    Ask {
        request: u64,
        query: Query,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FromGateway {
    Welcome {
        v: u32,
        right: Right,
        computer: String,
    },
    /// The whole list, sent after `Welcome` and after every change.
    Sessions {
        sessions: Vec<SessionInfo>,
    },
    From {
        session: String,
        message: FromSession,
    },
    Reply {
        request: u64,
        reply: Reply,
    },
    /// The connection ends after this.
    Closed {
        why: GatewayError,
    },
}
