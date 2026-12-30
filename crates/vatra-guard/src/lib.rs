//! The Guard: fixed rules that decide every effect. No I/O and no model.
#![forbid(unsafe_code)]

pub mod paths;
pub mod permit;
mod rules;
pub mod sandbox;
mod secrets;

pub use paths::{classify, linked_name, names, runs_later};
pub use permit::{Pending, Permit, Verdict};
pub use rules::{Context, decide, model_may_receive};
pub use sandbox::{Limits, Refusal, RunEnd, RunEnvironment, RunResult, Sandbox, SandboxPolicy, StopFlag, StreamKind};
pub use secrets::{scan_secrets, user_urls};
