//! 100 MB of output. One test in a binary of its own, so that its memory can be measured.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::{io::Write, time::Instant};

use common::{Fake, resident_kb, shell, start_in};
use pahreba_contracts::Exit;
use pahreba_terminal::TextRange;

#[test]
#[allow(clippy::print_stderr)]
fn a_hundred_megabytes_end_with_limited_memory() {
    const BYTES: usize = 100_000_000;
    let session = Fake::new();
    session.seen.lock().unwrap().discard = true;
    let before = resident_kb();
    let started = Instant::now();
    let script =
        format!("stty -opost; yes 'abcdefghijklmnopqrstuvwxyz0123456789 flood' | head -c {BYTES}; printf '\\r\\nend'");
    let mut running = start_in(std::sync::Arc::clone(&session), shell(&script));
    let mut peak = before;
    loop {
        peak = peak.max(resident_kb());
        if session.seen.lock().unwrap().bytes >= BYTES + 5 {
            break;
        }
        assert!(started.elapsed().as_secs() < 100, "too slow: {} bytes", session.seen.lock().unwrap().bytes);
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    assert_eq!(running.finish(), Exit::Done);
    let took = started.elapsed().as_secs_f64();
    let seen = session.seen.lock().unwrap();
    let rate = f64::from(u32::try_from(seen.pieces).unwrap()) / took;
    let _ = writeln!(
        std::io::stderr(),
        "100 MB in {took:.1} s: {:.1} MB/s, {} pieces ({rate:.0}/s), largest {} bytes, memory +{} KB at most",
        100.0 / took,
        seen.pieces,
        seen.largest,
        peak - before
    );
    assert!(seen.largest <= 32 * 1024);
    assert!(rate < 320.0, "{rate} pieces a second");
    assert!(peak - before < 60_000, "memory grew by {} KB", peak - before);
    assert_eq!(running.handle.text(TextRange::Last(1)), "end\n");
}
