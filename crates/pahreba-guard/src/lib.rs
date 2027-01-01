//! The Guard: fixed rules that decide every effect. No I/O and no model.
#![forbid(unsafe_code)]

mod guest;
pub mod paths;
pub mod permit;
mod rules;
pub mod sandbox;
mod secrets;

pub use guest::{GuestEnvironment, GuestPolicy, GuestProcess, Running, SECRET_PLACES, check_settings, is_key_variable};
pub use paths::{classify, is_invisible, runs_later};
pub use permit::{Pending, Permit, Verdict};
pub use rules::{Context, decide, model_may_receive};
pub use sandbox::{Limits, Refusal, RunEnd, RunEnvironment, RunResult, Sandbox, SandboxPolicy, StopFlag, StreamKind};
pub use secrets::{scan_secrets, user_urls};
