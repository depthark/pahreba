//! When to notify: a session begins to wait for a decision. Only its cleaned name is ever shown.

use std::collections::BTreeSet;

use pahreba_contracts::session::{SessionInfo, SessionState};

const NAME_CHARS: usize = 60;

/// Characters that hide or reorder what a person reads, as in `pahreba-cli`'s `safe`.
fn hidden(ch: char) -> bool {
    ch.is_control()
        || matches!(ch,
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180e}'
            | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{2800}'
            | '\u{3164}' | '\u{feff}' | '\u{ffa0}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}'
            | '\u{e0100}'..='\u{e01ef}')
}

/// One line of at most `max` characters without hidden ones.
#[must_use]
pub fn clean(text: &str, max: usize) -> String {
    let spaced: String =
        text.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| !hidden(*c)).collect();
    let line = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
    line.chars().take(max).collect::<String>().trim_end().to_owned()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiter {
    pub id: String,
    pub name: String,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Change {
    /// All that wait now.
    pub all: Vec<Waiter>,
    /// Those that began to wait since the last look.
    pub new: Vec<Waiter>,
}

/// The first look is silent: the window has just opened in front of the person.
#[derive(Default)]
pub struct Waiting {
    before: Option<BTreeSet<String>>,
}

impl Waiting {
    pub fn update(&mut self, sessions: &[SessionInfo]) -> Change {
        let all: Vec<Waiter> = sessions
            .iter()
            .filter(|session| session.state == SessionState::Blocked)
            .map(|session| {
                let name = clean(&session.name, NAME_CHARS);
                let name = if name.is_empty() { clean(&session.id, NAME_CHARS) } else { name };
                Waiter { id: session.id.clone(), name }
            })
            .collect();
        let new = match &self.before {
            Some(before) => all.iter().filter(|waiter| !before.contains(&waiter.id)).cloned().collect(),
            None => Vec::new(),
        };
        self.before = Some(all.iter().map(|waiter| waiter.id.clone()).collect());
        Change { all, new }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed step must fail the test")]
mod tests {
    use super::*;

    fn session(id: &str, name: &str, state: &str) -> SessionInfo {
        serde_json::from_value(serde_json::json!({
            "id": id, "name": name, "kind": "task", "state": state, "folder": "/x",
            "started_ms": 1, "changed_ms": 1
        }))
        .unwrap()
    }

    fn names(list: &[Waiter]) -> Vec<&str> {
        list.iter().map(|w| w.name.as_str()).collect()
    }

    #[test]
    fn once_for_each_time_a_session_begins_to_wait() {
        let mut waiting = Waiting::default();
        let first = waiting.update(&[session("1", "old", "blocked"), session("2", "notes", "working")]);
        assert_eq!((names(&first.all), names(&first.new)), (vec!["old"], vec![]));
        let both = [session("1", "old", "blocked"), session("2", "notes", "blocked")];
        assert_eq!(names(&waiting.update(&both).new), ["notes"]);
        assert!(waiting.update(&both).new.is_empty());
        assert!(waiting.update(&[session("2", "notes", "working")]).all.is_empty());
        assert_eq!(names(&waiting.update(&[session("2", "notes", "blocked")]).new), ["notes"]);
    }

    #[test]
    fn only_waiting_sessions_count() {
        let states = ["idle", "working", "done", "error", "lost"];
        let sessions: Vec<_> = states.iter().map(|state| session(state, state, state)).collect();
        assert!(Waiting::default().update(&sessions).all.is_empty());
    }

    #[test]
    fn names_are_cleaned() {
        assert_eq!(clean("a\u{1b}]52;\u{202e}b\n\n c\u{200b}\u{e0041}", 60), "a]52;b c");
        assert_eq!(clean(&"é".repeat(100), 60).chars().count(), 60);
        let hidden = Waiting::default().update(&[session("ab12", "\u{200b}\u{3164}", "blocked")]);
        assert_eq!(names(&hidden.all), ["ab12"]);
    }
}
