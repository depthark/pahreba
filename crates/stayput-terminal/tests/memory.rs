//! What a terminal costs. One test in a binary of its own.
#![cfg(unix)]
#![allow(clippy::unwrap_used)]

mod common;

use std::io::Write;

use common::{Fake, resident_kb, shell, start_in};
use stayput_terminal::TextRange;

/// Starts `count` terminals that run `script` and print `ready`, and returns what each cost.
fn cost(count: usize, script: &str, scrollback_bytes: usize) -> usize {
    let before = resident_kb();
    let running: Vec<_> = (0..count)
        .map(|_| {
            let session = Fake::new();
            session.seen.lock().unwrap().discard = true;
            let mut options = shell(script);
            options.scrollback_bytes = scrollback_bytes;
            start_in(session, options)
        })
        .collect();
    for terminal in &running {
        let until = std::time::Instant::now() + common::LIMIT;
        while !terminal.handle.text(TextRange::Screen).contains("ready") {
            assert!(std::time::Instant::now() < until);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
    (resident_kb().saturating_sub(before)) / count
}

#[test]
#[allow(clippy::print_stderr)]
fn an_idle_terminal_and_a_full_one() {
    let idle = cost(20, "echo ready; sleep 60", 8 << 20);
    let full = cost(4, "yes '0123456789 0123456789 0123456789' | head -n 20000; echo ready; sleep 60", 8 << 20);
    let _ = writeln!(std::io::stderr(), "memory: idle terminal {idle} KB, full 8 MB scrollback {full} KB");
    assert!(idle < 2_000, "{idle} KB");
    assert!(full < 12_000, "{full} KB");
}
