//! CONTRACT: only the lead architect changes this file (decision 0006).
//!
//! The policy can be built only from a permit, so a sandbox cannot be started for a command the
//! Guard has not seen. There is no "off" and no "open network" value.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use stayput_contracts::{Effect, NetRequest};

use crate::{
    guest::{GuestPolicy, Running},
    permit::Permit,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub wall: Duration,
    /// Output kept from the start and from the end together.
    pub output_bytes: usize,
}

/// Facts about this computer, collected by the core. Not influenced by the model.
#[derive(Clone, Debug)]
pub struct RunEnvironment {
    pub workspace: PathBuf,
    /// Empty folder used as HOME and TMPDIR.
    pub scratch: PathBuf,
    /// Toolchains that commands may read.
    pub read_only: Vec<PathBuf>,
    /// The complete environment of the command.
    pub env: Vec<(String, String)>,
    pub limits: Limits,
}

#[derive(Debug)]
pub struct SandboxPolicy {
    command: String,
    cwd: PathBuf,
    net: NetRequest,
    environment: RunEnvironment,
}

impl Permit {
    /// `None` when the permit is not for a command.
    #[must_use]
    pub fn sandbox_policy(&self, environment: &RunEnvironment) -> Option<SandboxPolicy> {
        match self.effect() {
            Effect::Run { command, cwd, net, .. } => Some(SandboxPolicy {
                command: command.clone(),
                cwd: cwd.path.clone(),
                net: net.clone(),
                environment: environment.clone(),
            }),
            _ => None,
        }
    }
}

impl SandboxPolicy {
    #[must_use]
    pub fn command(&self) -> &str {
        &self.command
    }
    #[must_use]
    pub fn cwd(&self) -> &Path {
        &self.cwd
    }
    #[must_use]
    pub fn net(&self) -> &NetRequest {
        &self.net
    }
    #[must_use]
    pub fn environment(&self) -> &RunEnvironment {
        &self.environment
    }
}

/// Set by Ctrl-C and `stayput stop`; the sandbox checks it and kills the whole process tree.
#[derive(Clone, Debug, Default)]
pub struct StopFlag(Arc<AtomicBool>);

impl StopFlag {
    pub fn stop(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamKind {
    Stdout,
    Stderr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunEnd {
    /// Exit code; 128 + signal when a signal ended the command.
    Exited(i32),
    TimedOut,
    Stopped,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunResult {
    pub end: RunEnd,
    /// Bytes dropped from the middle because of the output limit.
    pub dropped_bytes: u64,
}

/// The command did not start.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error("commands cannot be isolated on this system yet")]
    UnsupportedSystem,
    #[error("the program {0} is missing; it is needed to isolate commands")]
    MissingHelper(String),
    #[error("the system does not allow isolation: {0}")]
    NotAllowed(String),
    #[error("isolation could not be set up: {0}")]
    Setup(String),
}

pub trait Sandbox {
    /// Starts a harmless isolated command to prove that isolation works.
    ///
    /// # Errors
    /// The reason why every command will be refused.
    fn probe(&self) -> Result<(), Refusal>;

    /// Runs the command to its end. When this returns, no process of the command is alive.
    ///
    /// # Errors
    /// A [`Refusal`] means that nothing was started.
    fn run(
        &self,
        policy: &SandboxPolicy,
        stop: &StopFlag,
        on_output: &mut dyn FnMut(StreamKind, &[u8]),
    ) -> Result<RunResult, Refusal>;

    /// Starts a guest that keeps running, with its input and output open. A sandbox that cannot
    /// hold one refuses.
    ///
    /// # Errors
    /// A [`Refusal`] means that nothing was started.
    fn spawn(&self, policy: &GuestPolicy) -> Result<Running, Refusal> {
        let _ = policy;
        Err(Refusal::UnsupportedSystem)
    }
}
