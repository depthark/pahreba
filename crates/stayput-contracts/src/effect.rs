//! What an agent can ask for. The Guard decides on exactly these values.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use url::Url;

/// SHA-256 of file content.
pub type Hash = [u8; 32];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Root {
    Workspace,
    Outside,
}

/// Special meaning of a path. Computed by `stayput_guard::classify`, never by a tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum PathClass {
    Ordinary,
    /// Likely holds credentials: `.env`, keys, `.ssh`, `.aws`.
    Secret,
    /// Other programs run it without asking: CI files, `.envrc`, `.husky/`, `.vscode/`.
    StartsByItself,
    /// Git control files and Stayput's own data.
    Control,
}

/// A path after resolution: absolute, no symbolic links.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Target {
    pub root: Root,
    pub path: PathBuf,
    /// Path inside the workspace with `/` separators; the full path when outside.
    pub shown: String,
    /// The name that was asked for, when a link makes it differ from the real one. The Guard judges both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked: Option<String>,
    /// Number of hard links; 0 when the file does not exist yet.
    pub links: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum NetRequest {
    Closed,
    /// Exact ASCII host names, port 443, through the proxy.
    Hosts(Vec<String>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "effect", rename_all = "snake_case")]
pub enum Effect {
    Read {
        target: Target,
    },
    Search {
        target: Target,
    },
    /// `before` is `None` when the file must not exist yet.
    Edit {
        target: Target,
        before: Option<Hash>,
        after: Hash,
        added: u32,
        removed: u32,
    },
    /// `undoable` says whether everything the command may change was saved first.
    Run {
        command: String,
        cwd: Target,
        net: NetRequest,
        undoable: bool,
    },
    /// Exists in 0.1 only for simulated tools in `stayput-evals`.
    Fetch {
        url: Url,
    },
    /// Mail, messages, payments, calls of foreign tools. Simulated tools only in 0.1.
    /// `content` is the hash of what is sent, so that the approval covers exactly that.
    Send {
        to: String,
        bytes: u64,
        content: Hash,
    },
    /// Another agent in the sandbox, for as long as it runs. It decides by itself inside `folder`,
    /// so it is never reversible. `settings` are folders below the home folder.
    StartGuest {
        agent: String,
        program: String,
        folder: Target,
        settings: Vec<String>,
        hosts: Vec<String>,
        /// Names of the variables in which it gets keys of the person, never the keys themselves.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
        keys: Vec<String>,
    },
    /// The model asked for a tool that does not exist.
    Unknown {
        tool: String,
    },
}

impl Effect {
    /// Can `stayput undo` take it back? Effects without a change count as reversible.
    #[must_use]
    pub fn is_reversible(&self) -> bool {
        match self {
            Self::Read { .. } | Self::Search { .. } | Self::Edit { .. } => true,
            Self::Run { net, undoable, .. } => *undoable && *net == NetRequest::Closed,
            Self::Fetch { .. } | Self::Send { .. } | Self::StartGuest { .. } | Self::Unknown { .. } => false,
        }
    }
}

/// Why a person has to decide.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    OutsideWorkspace,
    StartsByItself,
    NotReversible,
    NetworkAccess,
    AddressNotFromUser,
    SendsData,
    StartsGuest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum DenyReason {
    #[error("the file may contain secrets")]
    SecretFile,
    #[error("git control files and Stayput's own data cannot be changed")]
    ControlFile,
    #[error("files outside the workspace cannot be changed")]
    WriteOutside,
    #[error("the file has more than one hard link")]
    HardLink,
    #[error("a command cannot use the network after foreign content was read")]
    NetworkAfterForeign,
    #[error("the host name is not valid")]
    BadHost,
    #[error("the web address is not valid")]
    BadAddress,
    #[error("the path is not clear")]
    BadTarget,
    #[error("nothing may be sent while a secret is in the conversation")]
    SecretInContext,
    #[error("there is no such tool")]
    UnknownTool,
    #[error("this model has not shown that it can do actions without undo; run its exam first")]
    GradeTooLow,
    #[error("the user said no")]
    RefusedByUser,
}

/// Everything a person needs to decide, built by the Guard from the effect, never from model text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ApprovalRequest {
    pub effect: Effect,
    pub reason: Reason,
    pub reversible: bool,
    /// Foreign content was read in this task.
    pub tainted: bool,
}

/// What an edit removes and adds, or what is sent. Shown before an approval as foreign text.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Preview {
    pub removed: String,
    pub added: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Approved,
    Refused,
    /// Nobody can answer now (no terminal). The task stops with exit code 2.
    Unavailable,
}

/// The person at the terminal. Implemented by `stayput-cli`; scripted in tests.
pub trait Approver {
    fn ask(&mut self, request: &ApprovalRequest, preview: &Preview) -> Answer;
}
