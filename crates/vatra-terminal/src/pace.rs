//! When output is sent on: at once when little happens, merged when much does.

use std::time::{Duration, Instant};

/// Largest piece of output in one event.
pub(crate) const PIECE: usize = 32 * 1024;
/// Time between pieces under load, and the longest a byte waits without load.
const INTERVAL: Duration = Duration::from_millis(16);
/// Pieces that may go at once before the rate applies: a long listing appears without a delay.
const BURST: f64 = 120.0;
/// About 10 MB a second.
const PER_SECOND: f64 = 300.0;
/// An echo of a key is at most this long.
const ECHO: usize = 1024;

pub(crate) struct Pace {
    tokens: f64,
    filled: Instant,
    sent: Instant,
}

impl Pace {
    pub(crate) fn new(now: Instant) -> Self {
        Self { tokens: BURST, filled: now, sent: now - INTERVAL }
    }

    /// How long to wait before `pending` bytes may be sent. `echo`: a key was typed and nothing was
    /// sent since.
    pub(crate) fn wait(&mut self, pending: usize, echo: bool, now: Instant) -> Duration {
        self.tokens = BURST.min(self.tokens + now.duration_since(self.filled).as_secs_f64() * PER_SECOND);
        self.filled = now;
        if echo && pending <= ECHO {
            return Duration::ZERO;
        }
        let for_token = Duration::from_secs_f64((1.0 - self.tokens).max(0.0) / PER_SECOND);
        let for_more =
            if pending >= PIECE { Duration::ZERO } else { INTERVAL.saturating_sub(now.duration_since(self.sent)) };
        for_token.max(for_more)
    }

    pub(crate) fn sent(&mut self, now: Instant) {
        self.tokens = (self.tokens - 1.0).max(0.0);
        self.sent = now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_echo_goes_at_once_and_a_flood_is_held_to_a_rate() {
        let start = Instant::now();
        let mut pace = Pace::new(start);
        pace.sent(start);
        assert_eq!(pace.wait(1, true, start), Duration::ZERO);
        assert!(pace.wait(1, false, start) <= INTERVAL);
        let (mut now, mut pieces) = (start, 0);
        while now < start + Duration::from_secs(10) {
            now += pace.wait(PIECE, false, now).max(Duration::from_micros(100));
            if pace.wait(PIECE, false, now).is_zero() {
                pace.sent(now);
                pieces += 1;
            }
        }
        assert!((3000..=3000 + 121).contains(&pieces), "{pieces}");
    }
}
