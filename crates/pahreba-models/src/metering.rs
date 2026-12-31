//! Numbers about an answer and the words that go with them. Every number says where it is from, and
//! a number that is not known is never shown as zero.
//!
//! The energy per 1,000 output tokens, and leaving it out when it cannot be known, follow
//! `WattLlama` (MIT).

use std::time::Instant;

use pahreba_contracts::{Figure, Usage};

pub(crate) fn millis(since: Instant) -> u64 {
    u64::try_from(since.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// Speed from the clock, for engines that do not report one.
pub(crate) fn measured_speed(usage: Option<&Usage>, wall_ms: u64, first_token_ms: u64) -> Figure {
    let generating = wall_ms.saturating_sub(first_token_ms);
    match usage {
        Some(usage) if usage.output > 0 && generating > 0 => {
            Figure::MeasuredByPahreba { value: usage.output as f64 * 1000.0 / generating as f64 }
        }
        _ => Figure::NotAvailable,
    }
}

/// Watt hours per 1,000 output tokens, from a wattage the user entered. Always an estimate.
#[must_use]
pub fn estimate_energy(watts: Option<f64>, busy_seconds: f64, output_tokens: u64) -> Figure {
    let Some(watts) = watts.filter(|watts| watts.is_finite() && *watts > 0.0) else { return Figure::NotAvailable };
    if output_tokens == 0 || !busy_seconds.is_finite() || busy_seconds <= 0.0 {
        return Figure::NotAvailable;
    }
    let watt_hours = watts * busy_seconds / 3600.0;
    Figure::Estimated {
        value: watt_hours / (output_tokens as f64 / 1000.0),
        basis: format!("the {watts} W you entered"),
    }
}

/// `source` is the name of the engine or provider.
#[must_use]
pub fn tokens_line(usage: Option<&Usage>, source: &str) -> String {
    match usage {
        Some(usage) => {
            let input = usage.input + usage.cache_read + usage.cache_write;
            let cached = match usage.cache_read {
                0 => String::new(),
                read => format!(" ({read} from cache)"),
            };
            format!("Tokens: {input} in{cached}, {} out (reported by {source})", usage.output)
        }
        None => "Tokens: not reported.".to_owned(),
    }
}

/// `network` is true when the measured time includes the way to the provider.
#[must_use]
pub fn speed_line(speed: &Figure, source: &str, network: bool) -> String {
    let (value, how) = match speed {
        Figure::ReportedByEngine { value } => (value, format!("reported by {source}")),
        Figure::MeasuredByPahreba { value } if network => (value, "measured by Pahreba, includes network".to_owned()),
        Figure::MeasuredByPahreba { value } => (value, "measured by Pahreba".to_owned()),
        Figure::Estimated { value, basis } => (value, format!("estimate from {basis}")),
        Figure::NotAvailable => return "Speed: not measured.".to_owned(),
    };
    format!("Speed: {value:.0} tokens per second ({how})")
}

/// Pahreba has no power sensor to read on any system yet, so without a wattage nothing is said.
#[must_use]
pub fn energy_line(energy: &Figure) -> String {
    let per = "Wh per 1,000 output tokens";
    match energy {
        Figure::Estimated { value, basis } => {
            format!("Energy: about {} {per}. Estimate from {basis}, not measured.", rounded(*value))
        }
        Figure::MeasuredByPahreba { value } => format!("Energy: {} {per} (measured by Pahreba)", rounded(*value)),
        Figure::ReportedByEngine { value } => format!("Energy: {} {per} (reported by the engine)", rounded(*value)),
        Figure::NotAvailable => "Energy: not measured on this computer.".to_owned(),
    }
}

/// Small values must not read as zero.
fn rounded(value: f64) -> String {
    if value >= 0.1 { format!("{value:.1}") } else { format!("{value:.3}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn energy_needs_the_users_watts_and_is_called_an_estimate() {
        // 250 W for 72 s is 5 Wh; for 10,000 tokens that is 0.5 Wh per 1,000.
        let estimate = estimate_energy(Some(250.0), 72.0, 10_000);
        assert_eq!(
            energy_line(&estimate),
            "Energy: about 0.5 Wh per 1,000 output tokens. Estimate from the 250 W you entered, not measured."
        );
        for unknown in [estimate_energy(None, 72.0, 10), estimate_energy(Some(250.0), 72.0, 0)] {
            assert_eq!(energy_line(&unknown), "Energy: not measured on this computer.");
        }
    }

    #[test]
    fn each_kind_of_number_has_its_own_words() {
        let usage = Usage { input: 271, cache_read: 0, cache_write: 0, output: 25 };
        assert_eq!(tokens_line(Some(&usage), "llama-server"), "Tokens: 271 in, 25 out (reported by llama-server)");
        assert_eq!(tokens_line(None, "llama-server"), "Tokens: not reported.");
        let speed = Figure::ReportedByEngine { value: 135.2 };
        assert_eq!(
            speed_line(&speed, "llama-server", false),
            "Speed: 135 tokens per second (reported by llama-server)"
        );
        assert_eq!(
            speed_line(&Figure::MeasuredByPahreba { value: 40.0 }, "anthropic", true),
            "Speed: 40 tokens per second (measured by Pahreba, includes network)"
        );
        assert_eq!(measured_speed(Some(&usage), 100, 100), Figure::NotAvailable);
    }
}
