//! Isolation of commands (decision 0006).
//!
//! A command runs as: `pahreba` -> supervisor (the same program, see [`run_as_helper`]) ->
//! `sandbox-exec` or `bwrap` -> `/bin/sh`. The supervisor kills the whole tree when the command
//! ends, when it is stopped and when `pahreba` dies. On Windows every command is refused.
//!
//! A guest agent runs the same way with its input and output open, without a wall clock, and with
//! its own settings folders (`Sandbox::spawn`, see `pahreba-guests/SANDBOX.md`).
//!
//! # What the sandbox cannot prevent
//!
//! The core has to compare the workspace after each run (decision 0005):
//! - on both systems, changes to files that start by themselves (`.envrc`, `.husky/`, ...);
//! - on Linux, git control files that did not exist before the run: a repository created below the
//!   workspace root (`sub/.git/hooks`), a nested repository made again after its parent folder was
//!   renamed, and a `.git` that is a symbolic link and was replaced.
//!
//! macOS prevents the second group by name. Linux can only protect what exists when the command
//! starts, plus placeholders in every repository that is found and at the workspace root.
//!
//! # What a caller has to know
//!
//! - The program that uses [`system`] must call [`run_as_helper`] first in its `main`; without it
//!   every command is refused.
//! - Files with a hard link from outside the workspace are hidden, so local git clones and `pnpm`
//!   stores may not work inside a command.
//! - A CI runner with Ubuntu 24.04 or newer needs `bubblewrap` installed and
//!   `sysctl -w kernel.apparmor_restrict_unprivileged_userns=0` (or an AppArmor profile that
//!   gives `bwrap` user namespaces). A Docker container needs `--security-opt seccomp=unconfined
//!   --security-opt systempaths=unconfined` and tests run as an ordinary user.

use pahreba_guard::{Refusal, RunResult, Sandbox, SandboxPolicy, StopFlag, StreamKind};

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod address;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod client;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod frame;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod output;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod proxy;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod scan;
#[cfg(target_os = "macos")]
mod seatbelt;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod supervisor;
#[cfg(target_os = "macos")]
mod sweep;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod unix;

const HELPER_FLAG: &str = "--pahreba-sandbox-helper";

/// CONTRACT. The backend for this system. Refuses every command where none exists.
#[must_use]
pub fn system() -> Box<dyn Sandbox> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    return Box::new(unix::Isolated::default());
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    Box::new(RefuseAll)
}

/// CONTRACT. `pahreba` calls this before it reads its arguments. When the process was started as a
/// helper inside or around a sandbox, this does the helper's work and returns its exit code.
#[must_use]
pub fn run_as_helper() -> Option<std::process::ExitCode> {
    let mut args = std::env::args_os().skip(1);
    if args.next()? != HELPER_FLAG {
        return None;
    }
    let role = args.next()?;
    let rest: Vec<std::ffi::OsString> = args.collect();
    Some(helper(&role, &rest))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn helper(role: &std::ffi::OsStr, rest: &[std::ffi::OsString]) -> std::process::ExitCode {
    match role.to_str() {
        Some("supervise") => supervisor::main(),
        #[cfg(target_os = "linux")]
        Some("inner") => linux::inner::main(rest),
        #[cfg(target_os = "linux")]
        Some("bridge") => linux::inner::bridge(rest),
        _ => {
            let _ = rest;
            std::process::ExitCode::from(64)
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn helper(_role: &std::ffi::OsStr, _rest: &[std::ffi::OsString]) -> std::process::ExitCode {
    std::process::ExitCode::from(64)
}

/// Hooks for tests. Not compiled into release builds.
#[cfg(all(debug_assertions, any(target_os = "linux", target_os = "macos")))]
#[doc(hidden)]
pub mod testing {
    use std::{path::PathBuf, sync::Arc};

    use pahreba_guard::Sandbox;

    pub use crate::proxy::Dialer;

    /// The real backend with a replaced `sandbox-exec` or `bwrap`, or a replaced network.
    /// The proxy still checks every address that `dialer` resolves.
    #[must_use]
    pub fn system(tool: Option<PathBuf>, dialer: Option<Arc<dyn Dialer>>) -> Box<dyn Sandbox> {
        Box::new(crate::unix::Isolated::new(tool, dialer))
    }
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
