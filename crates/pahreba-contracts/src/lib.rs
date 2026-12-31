//! Shared data types of Pahreba. No logic beyond joining labels.
//!
//! CONTRACT: only the lead architect changes this crate (see `docs/decisions/0001`).

pub mod effect;
pub mod event;
pub mod gateway;
pub mod label;
pub mod model;
pub mod notice;
pub mod session;
pub mod tool;

pub use effect::{
    Answer, ApprovalRequest, Approver, DenyReason, Effect, Hash, NetRequest, PathClass, Preview, Reason, Root, Target,
};
pub use event::{Envelope, Exit, Record, UiEvent};
pub use label::{Confidentiality, Integrity, Label};
pub use model::{
    Block, Completion, Figure, Grade, Locality, Message, Model, ModelError, ModelFuture, ModelInfo, ModelRequest, Role,
    Stop, StreamEvent, Timing, Usage,
};
pub use notice::{Failure, LimitKind, Notice};
pub use session::{Body, Session, SessionEvent, SessionInfo, SessionKind, SessionState};
pub use tool::{ToolOutput, ToolSpec};
