//! The one place where credentials are cut out of what a session keeps on the disk and shows in lists.
//! Every body of a session runs behind it.

use std::{
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use stayput_contracts::{
    Answer, Body, Exit, Preview, Session, SessionEvent, SessionInfo,
    session::{Input, Question},
};
use stayput_core::without_secrets;

/// Text that is longer is not looked through again from its start, except inside a private key, which
/// is never longer than the second number.
const LOOK_BACK: usize = 8 * 1024;
const LONGEST_KEY: usize = 32 * 1024;

/// Text that comes in pieces, given on as whole lines and sentences without secrets. A secret that arrives in pieces
/// would pass a check of the pieces.
#[derive(Default)]
pub struct Lines {
    all: String,
    /// Bytes of the text that were looked at, and of the cleaned text that were passed on.
    seen: usize,
    passed: usize,
}

impl Lines {
    /// The new whole lines, and the whole sentences of an open line that cannot hold a secret.
    pub fn add(&mut self, text: &str) -> Option<String> {
        self.all.push_str(text);
        let whole = self.all.rfind('\n').map_or(0, |at| at + 1);
        let done = self.all.get(..whole).unwrap_or_default();
        // The end of a private key that is still open must be recognised as such.
        let key_is_open = done.rfind("-----BEGIN") > done.rfind("-----END");
        let end = whole + if key_is_open { 0 } else { sentences(self.all.get(whole..).unwrap_or_default()) };
        if end <= self.seen {
            return None;
        }
        let new = self.up_to(end);
        if whole > if key_is_open { LONGEST_KEY } else { LOOK_BACK } {
            let done = without_secrets(self.all.get(..whole).unwrap_or_default());
            self.passed = self.passed.saturating_sub(done.len());
            self.seen -= whole;
            self.all.drain(..whole);
        }
        new
    }

    /// What is left, at the end of the text.
    pub fn end(&mut self) -> Option<String> {
        let rest = self.up_to(self.all.len());
        *self = Self::default();
        rest
    }

    fn up_to(&mut self, end: usize) -> Option<String> {
        let clean = without_secrets(self.all.get(..end).unwrap_or_default());
        let new = clean.get(self.passed..).filter(|new| !new.is_empty()).map(str::to_owned);
        self.passed = self.passed.max(clean.len());
        self.seen = self.seen.max(end);
        new
    }
}

/// Bytes of the whole sentences at the start of an open line. Only up to a character or word that can begin a
/// secret with a name: what follows may belong to it, so that waits for the end of the line. So does a very long line,
/// which would be looked through again for each of its sentences.
fn sentences(line: &str) -> usize {
    if line.len() > LOOK_BACK {
        return 0;
    }
    let head = line.split([':', '=']).next().unwrap_or_default();
    let lower = head.to_ascii_lowercase();
    if ["bearer", "basic", "-----"].iter().any(|word| lower.contains(word)) {
        return 0;
    }
    [". ", "! ", "? "].iter().filter_map(|end| head.rfind(end)).max().map_or(0, |at| at + 2)
}

/// A body whose session hears no secrets.
pub struct KeepOut(pub Box<dyn Body>);

impl Body for KeepOut {
    fn screen(&self) -> Option<Box<dyn Fn() -> SessionEvent + Send + Sync>> {
        self.0.screen()
    }

    fn run(self: Box<Self>, session: Arc<dyn Session>) -> Exit {
        let clean = Arc::new(Clean { session, open: Mutex::default() });
        let exit = self.0.run(Arc::clone(&clean) as Arc<dyn Session>);
        clean.flush();
        exit
    }
}

#[derive(Default)]
struct Open {
    thought: bool,
    lines: Lines,
}

struct Clean {
    session: Arc<dyn Session>,
    /// What a guest agent is saying.
    open: Mutex<Open>,
}

impl Clean {
    fn flush(&self) {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        self.end(&mut open);
    }

    fn end(&self, open: &mut Open) {
        if let Some(text) = open.lines.end() {
            self.session.emit(SessionEvent::GuestText { text, thought: open.thought });
        }
    }

    fn guest_text(&self, text: &str, thought: bool) {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        if open.thought != thought {
            self.end(&mut open);
            open.thought = thought;
        }
        if let Some(text) = open.lines.add(text) {
            self.session.emit(SessionEvent::GuestText { text, thought });
        }
    }
}

impl Session for Clean {
    fn emit(&self, event: SessionEvent) {
        let event = match event {
            SessionEvent::GuestText { text, thought } => return self.guest_text(&text, thought),
            // Nothing of it is kept, and it comes often.
            SessionEvent::Output { .. } | SessionEvent::Screen { .. } => return self.session.emit(event),
            SessionEvent::Said { text, tag } => SessionEvent::Said { text: without_secrets(&text), tag },
            SessionEvent::Stayput { text, error } => SessionEvent::Stayput { text: without_secrets(&text), error },
            SessionEvent::Title { title } => SessionEvent::Title { title: without_secrets(&title) },
            SessionEvent::GuestTool { id, title, step, output } => SessionEvent::GuestTool {
                id,
                title: without_secrets(&title),
                step,
                output: output.map(|output| without_secrets(&output)),
            },
            other => other,
        };
        self.flush();
        self.session.emit(event);
    }

    fn ask(&self, question: Question) -> Answer {
        self.flush();
        self.session.ask(match question {
            // The effect stays as it is: the person must see what will happen.
            Question::Guard { request, preview } => {
                let Preview { removed, added } = preview;
                let preview = Preview { removed: without_secrets(&removed), added: without_secrets(&added) };
                Question::Guard { request, preview }
            }
            Question::Guest { title, detail } => {
                Question::Guest { title: without_secrets(&title), detail: without_secrets(&detail) }
            }
        })
    }

    fn next(&self, wait: Duration) -> Option<Input> {
        self.session.next(wait)
    }

    fn stopping(&self) -> bool {
        self.session.stopping()
    }

    fn update(&self, change: &mut dyn FnMut(&mut SessionInfo)) {
        self.session.update(&mut |info| {
            change(info);
            info.title = info.title.take().map(|title| without_secrets(&title));
            // A command line with a hole in it would do something else, so it is not offered.
            info.resume = info.resume.take().filter(|words| {
                let line = words.join(" ");
                without_secrets(&line) == line
            });
        });
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed step must fail the test")]
mod tests {
    use stayput_contracts::session::GuestStep;

    use super::*;

    const KEY: &str = "ghp_aB3dE5fG7hJ9kL1mN3pQ5rS7tU9vW1xY3zA5";

    #[derive(Default)]
    struct Seen(Mutex<Vec<String>>);

    impl Session for Seen {
        fn emit(&self, event: SessionEvent) {
            self.0.lock().unwrap().push(serde_json::to_string(&event).unwrap());
        }
        fn ask(&self, question: Question) -> Answer {
            self.0.lock().unwrap().push(serde_json::to_string(&question).unwrap());
            Answer::Refused
        }
        fn next(&self, _: Duration) -> Option<Input> {
            None
        }
        fn stopping(&self) -> bool {
            false
        }
        fn update(&self, change: &mut dyn FnMut(&mut SessionInfo)) {
            let info =
                r#"{"id":"1","name":"n","kind":"terminal","state":"idle","folder":"/w","started_ms":1,"changed_ms":1}"#;
            let mut info: SessionInfo = serde_json::from_str(info).unwrap();
            change(&mut info);
            self.0.lock().unwrap().push(serde_json::to_string(&info).unwrap());
        }
    }

    struct Talks;

    impl Body for Talks {
        fn run(self: Box<Self>, session: Arc<dyn Session>) -> Exit {
            let (a, b) = KEY.split_at(11);
            for text in ["the key is ", a, b, " and more"] {
                session.emit(SessionEvent::GuestText { text: text.into(), thought: false });
            }
            session.emit(SessionEvent::GuestText { text: format!("thinking of {KEY}"), thought: true });
            session.emit(SessionEvent::Said { text: format!("use {KEY}"), tag: None });
            session.emit(SessionEvent::Title { title: KEY.into() });
            session.emit(SessionEvent::GuestTool {
                id: "1".into(),
                title: format!("curl {KEY}"),
                step: GuestStep::Done,
                output: Some(KEY.into()),
            });
            session.ask(Question::Guest { title: KEY.into(), detail: format!("input: {KEY}") });
            session.update(&mut |info| {
                info.title = Some(KEY.into());
                info.resume = Some(vec!["x".into(), "--token".into(), KEY.into()]);
            });
            session.emit(SessionEvent::GuestText { text: "last words".into(), thought: false });
            Exit::Done
        }
    }

    #[test]
    fn nothing_that_a_session_keeps_holds_a_secret_and_the_order_stays() {
        let seen = Arc::new(Seen::default());
        assert_eq!(Box::new(KeepOut(Box::new(Talks))).run(Arc::clone(&seen) as Arc<dyn Session>), Exit::Done);
        let seen = seen.0.lock().unwrap();
        assert!(seen.iter().all(|line| !line.contains("aB3dE5")), "{seen:#?}");
        let order = ["the key is", "thinking of", "use ", "title", "curl", "input: ", "\"resume\":null", "last words"];
        assert_eq!(seen.len(), order.len(), "{seen:#?}");
        for (line, part) in seen.iter().zip(order) {
            assert!(line.contains(part), "no {part:?} in {line}");
        }
    }

    #[test]
    fn a_long_text_keeps_its_open_key_in_mind() {
        let mut lines = Lines::default();
        let mut out = String::new();
        for _ in 0..3000 {
            out.extend(lines.add("some words of a long answer that goes on\n"));
        }
        assert!(lines.all.len() < 2 * LOOK_BACK);
        out.extend(lines.add("-----BEGIN PRIVATE KEY-----\n"));
        for _ in 0..100 {
            out.extend(lines.add("MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQ\n"));
        }
        out.extend(lines.end());
        assert_eq!(out.matches("some words").count(), 3000);
        assert!(!out.contains("MIIE"));
    }
}
