//! The acceptance tests of research/02-sandbox.md, section 4, on real processes.
//!
//! This program has its own `main`, because the sandbox starts it again as its helper. It is also
//! the tool that the attacks inside the sandbox use (`__tool`). Every escape test has a control:
//! the same action outside the sandbox works. All files are invented and temporary.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::print_stdout, unsafe_code)]

use std::process::ExitCode;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "cases/mod.rs"]
mod cases;

fn main() -> ExitCode {
    if let Some(code) = stayput_sandbox::run_as_helper() {
        return code;
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    return cases::main();
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        // Acceptance test 9: nothing is started where no backend exists.
        let refusal = stayput_sandbox::system().probe();
        assert_eq!(refusal, Err(stayput_guard::Refusal::UnsupportedSystem));
        println!("test result: ok. 1 passed");
        ExitCode::SUCCESS
    }
}
