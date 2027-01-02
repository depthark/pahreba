//! Tests of the guest body against a scripted agent. This program is that agent when it is
//! started with `--fake-agent`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::print_stdout)]
#![cfg_attr(not(unix), allow(dead_code, reason = "most of these tests need Unix"))]

mod fake;
mod rig;
mod talk;

#[cfg(all(debug_assertions, any(target_os = "linux", target_os = "macos")))]
mod boxed;
#[cfg(target_os = "macos")]
mod seatbelt;

use std::{process::ExitCode, thread};

type Test = (&'static str, fn());

fn main() -> ExitCode {
    // The sandbox starts this program again as its helper.
    if let Some(code) = stayput_sandbox::run_as_helper() {
        return code;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|first| first == "--fake-agent") {
        fake::run(args.get(1..).unwrap_or_default());
        return ExitCode::SUCCESS;
    }
    #[cfg(all(debug_assertions, any(target_os = "linux", target_os = "macos")))]
    if args.first().is_some_and(|first| first == "--stayput") {
        boxed::stayput_to_be_killed(std::path::Path::new(args.get(1).map_or("", String::as_str)));
        return ExitCode::SUCCESS;
    }
    #[cfg(unix)]
    let mut tests: Vec<Test> = talk::TESTS.to_vec();
    #[cfg(not(unix))]
    let mut tests: Vec<Test> = Vec::new();
    #[cfg(target_os = "macos")]
    tests.extend_from_slice(seatbelt::TESTS);
    #[cfg(all(debug_assertions, any(target_os = "linux", target_os = "macos")))]
    tests.extend_from_slice(boxed::TESTS);
    // Like the default harness: words that are not options pick tests by name.
    let wanted: Vec<&String> = args.iter().filter(|arg| !arg.starts_with('-')).collect();
    tests.retain(|(name, _)| wanted.is_empty() || wanted.iter().any(|part| name.contains(part.as_str())));
    let running: Vec<_> = tests.into_iter().map(|(name, test)| (name, thread::spawn(test))).collect();
    let mut failed = 0;
    let count = running.len();
    for (name, test) in running {
        let ok = test.join().is_ok();
        failed += usize::from(!ok);
        println!("test {name} ... {}", if ok { "ok" } else { "FAILED" });
    }
    println!("\n{} passed, {failed} failed", count - failed);
    if failed == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
