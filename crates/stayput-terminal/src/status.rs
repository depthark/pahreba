//! OSC 7501, program status: a program says what it is doing. Untrusted, and only ever a state.

use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};
use stayput_contracts::SessionState;

const MAX_SEQUENCE: usize = 4096;
const MAX_RECORDS: usize = 256;

/// The answer to the feature query. It contains nothing from any report.
pub(crate) const QUERY_REPLY: &[u8] =
    b"\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x1b\\";

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Idle,
    Working,
    Done,
    Blocked,
    Error,
}

/// One record per id, the newest last. The id of the root record is empty.
#[derive(Default)]
pub(crate) struct Records(Vec<(String, State)>);

impl Records {
    /// What the whole terminal is doing. `done` and `error` mean the program is at rest: a session
    /// with a running terminal must never look finished because of something it printed.
    pub(crate) fn state(&self) -> SessionState {
        let has = |state| self.0.iter().any(|(_, s)| *s == state);
        if has(State::Blocked) {
            SessionState::Blocked
        } else if has(State::Working) {
            SessionState::Working
        } else {
            SessionState::Idle
        }
    }

    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }

    /// A new shell prompt: whatever was working or waiting is gone.
    pub(crate) fn prompt(&mut self) {
        self.0.retain(|(_, s)| !matches!(s, State::Working | State::Blocked));
    }

    /// Applies the pairs after `7501;`. A report that breaks a rule changes nothing.
    pub(crate) fn report(&mut self, body: &str, sequence_length: usize) {
        if sequence_length > MAX_SEQUENCE {
            return;
        }
        let Some(report) = parse(body) else { return };
        match report {
            Report::Clear(None) => self.0.clear(),
            Report::Clear(Some(id)) => {
                let below = format!("{id}/");
                self.0.retain(|(other, _)| *other != id && !other.starts_with(&below));
            }
            Report::Set(id, state) => {
                self.0.retain(|(other, _)| *other != id);
                if self.0.len() >= MAX_RECORDS {
                    self.0.remove(0);
                }
                self.0.push((id, state));
            }
        }
    }
}

enum Report {
    Clear(Option<String>),
    Set(String, State),
}

fn parse(body: &str) -> Option<Report> {
    let (mut state, mut id) = (None, None);
    for pair in body.split(':') {
        let Some((key, value)) = pair.split_once('=') else { continue };
        let (key, value) = (key.trim(), value.trim());
        if key.len() > 16 {
            return None;
        }
        if key.is_empty() || !value.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.,+/=-".contains(&b)) {
            continue;
        }
        match key {
            "state" => state = Some(value),
            "id" => id = Some(value),
            "msg" => check_text(value, 2732, 2048)?,
            "title" => check_text(value, 256, 192)?,
            "app" if value.len() > 32 => return None,
            _ => {}
        }
    }
    if let Some(id) = id
        && !valid_id(id)
    {
        return None;
    }
    let state = match state? {
        "clear" => return Some(Report::Clear(id.map(str::to_owned))),
        "idle" => State::Idle,
        "working" => State::Working,
        "done" => State::Done,
        "blocked" => State::Blocked,
        "error" => State::Error,
        _ => return None,
    };
    Some(Report::Set(id.unwrap_or_default().to_owned(), state))
}

/// Free text is not shown anywhere yet, but a bad value still discards the report.
fn check_text(value: &str, encoded: usize, decoded: usize) -> Option<()> {
    if value.len() > encoded {
        return None;
    }
    let bytes = STANDARD_NO_PAD.decode(value.trim_end_matches('=')).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    (text.len() <= decoded && !text.chars().any(char::is_control)).then_some(())
}

fn valid_id(id: &str) -> bool {
    let segment =
        |s: &str| (1..=32).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.+-".contains(&b));
    id.len() <= 128 && id.split('/').count() <= 8 && id.split('/').all(segment)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(reports: &[&str]) -> SessionState {
        let mut records = Records::default();
        for report in reports {
            records.report(report, report.len() + 9);
        }
        records.state()
    }

    #[test]
    fn states_are_joined_over_records() {
        assert_eq!(after(&["state=working"]), SessionState::Working);
        assert_eq!(after(&["state=working", "state=blocked:id=a/b:kind=permission"]), SessionState::Blocked);
        assert_eq!(after(&["state=blocked:id=a/b", "state=clear:id=a"]), SessionState::Idle);
        assert_eq!(after(&["state=working", "state=done"]), SessionState::Idle);
        assert_eq!(after(&["state=working", "state=error"]), SessionState::Idle);
        assert_eq!(after(&["state=working", "state=clear"]), SessionState::Idle);
    }

    #[test]
    fn a_bad_report_changes_nothing() {
        for bad in [
            "state=sleeping",
            "msg=aGk=",
            "state=blocked:id=a//b",
            "state=blocked:id=../../",
            "state=blocked:msg=!!!:title=%",
            "state=blocked:msg=YQpi",
            "state=blocked:msg=A",
        ] {
            let ignored = after(&["state=working", bad]);
            // A value outside the alphabet skips only its pair, the last case but two included.
            if bad.contains('!') {
                assert_eq!(ignored, SessionState::Blocked, "{bad}");
            } else {
                assert_eq!(ignored, SessionState::Working, "{bad}");
            }
        }
        let long = format!("state=blocked:msg={}", "QUFB".repeat(700));
        assert_eq!(after(&[&long]), SessionState::Idle);
    }

    #[test]
    fn records_are_limited() {
        let mut records = Records::default();
        for n in 0..1000 {
            records.report(&format!("state=working:id=w{n}"), 40);
        }
        assert_eq!(records.0.len(), MAX_RECORDS);
    }
}
