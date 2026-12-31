//! The core: agent loop, journal and tools. It has no rights of its own (decision 0004).
#![forbid(unsafe_code)]

mod act;
pub mod agent;
mod blobs;
mod chain;
mod environment;
mod files;
pub mod journal;
mod listing;
mod locks;
mod resume;
mod scratch;
#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed step must fail the test")]
mod secret_tests;
mod snapshot;
pub mod store;
pub mod tool;
pub mod tools;
pub mod workspace;

pub use agent::{Agent, Inbox, Limits, NoInbox};
pub use environment::run_environment;
pub use journal::{Entry, Intent, Journal, JournalError, without_secrets};
pub use scratch::Scratch;
pub use store::{Store, StoreError, TaskState, TaskSummary, UndoReport};
pub use tool::{Plan, Tool};
pub use workspace::Workspace;
