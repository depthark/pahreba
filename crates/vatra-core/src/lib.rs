//! The core: agent loop, journal and tools. It has no rights of its own (decision 0004).
#![forbid(unsafe_code)]

pub mod agent;
pub mod journal;
pub mod store;
pub mod tool;
pub mod tools;
pub mod workspace;

pub use agent::{Agent, Limits};
pub use journal::{Entry, Intent, Journal, JournalError};
pub use store::{Store, StoreError, TaskState, TaskSummary, UndoReport};
pub use tool::{Plan, Tool};
pub use workspace::Workspace;
