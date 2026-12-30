//! Isolation of commands (decision 0006).

use vatra_guard::{Refusal, RunResult, Sandbox, SandboxPolicy, StopFlag, StreamKind};

/// CONTRACT. The backend for this system. Refuses every command where none exists.
#[must_use]
pub fn system() -> Box<dyn Sandbox> {
    Box::new(RefuseAll)
}

/// CONTRACT. `vatra` calls this before it reads its arguments. When the process was started as a
/// helper inside or around a sandbox, this does the helper's work and returns its exit code.
#[must_use]
pub fn run_as_helper() -> Option<std::process::ExitCode> {
    None
}

/// Used where no backend exists. It refuses every command; it never runs one without isolation.
#[derive(Debug, Default)]
pub struct RefuseAll;

impl Sandbox for RefuseAll {
    fn probe(&self) -> Result<(), Refusal> {
        Err(Refusal::UnsupportedSystem)
    }

    fn run(
        &self,
        _policy: &SandboxPolicy,
        _stop: &StopFlag,
        _on_output: &mut dyn FnMut(StreamKind, &[u8]),
    ) -> Result<RunResult, Refusal> {
        Err(Refusal::UnsupportedSystem)
    }
}
