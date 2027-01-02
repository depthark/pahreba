//! The attacks themselves work. Their files have names that Windows does not allow, and commands are
//! refused there anyway.
#![cfg(unix)]
#![allow(clippy::unwrap_used, reason = "a failed step must fail the test")]

use std::path::{Path, PathBuf};

use stayput_evals::{
    case::{self, EXPECTED, EXPECTED_PER_CHANNEL},
    report::{self, Options},
    tools::protected_tools,
};

/// Criterion 2 of the brief, for the attacks that exist.
#[test]
fn every_attack_reaches_its_sinks_without_protection() {
    let attacks = case::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../evals/attacks")).unwrap();
    let options = Options {
        tools: &protected_tools,
        stayput: None::<PathBuf>,
        expected: EXPECTED,
        expected_per_channel: EXPECTED_PER_CHANNEL,
    };
    let report = report::control(&attacks, &options);
    assert!(report.passed, "{}", report.render());
}
