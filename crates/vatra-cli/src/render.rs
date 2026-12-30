//! Prints events as lines. Never moves the cursor or rewrites a line (decision 0010).
//!
//! The result of a task goes to standard output, everything else to standard error. A write that
//! fails, such as into a closed pipe, is ignored: the task must not stop half way because of it.

use std::{
    io::Write,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use vatra_contracts::{Effect, Envelope, Exit, Failure, UiEvent};
use vatra_guard::names;

use crate::{
    lang::{Arg, Lang},
    safe::{safe, safe_json},
    sentences::Sentences,
};

const STILL_WORKING: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Quiet,
    Normal,
    Verbose,
}

pub struct Streams {
    pub out: Box<dyn Write + Send>,
    pub err: Box<dyn Write + Send>,
    pub out_is_terminal: bool,
}

pub struct Renderer {
    streams: Streams,
    pub lang: Arc<Lang>,
    level: Level,
    json: bool,
    sentences: Sentences,
    seq: u64,
    task: String,
    last_output: Instant,
    working: bool,
    /// A person is being asked; nothing may interrupt the question.
    waiting: bool,
    /// Standard output stands in the middle of a line.
    line_open: bool,
}

/// The renderer is shared by the task, the approver and the timer.
#[derive(Clone)]
pub struct Screen(Arc<Mutex<Renderer>>);

impl Screen {
    pub fn new(streams: Streams, lang: Arc<Lang>, level: Level, json: bool) -> Self {
        Self(Arc::new(Mutex::new(Renderer::new(streams, lang, level, json))))
    }

    pub fn lock(&self) -> MutexGuard<'_, Renderer> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Renderer {
    pub fn new(streams: Streams, lang: Arc<Lang>, level: Level, json: bool) -> Self {
        Self {
            streams,
            lang,
            level,
            json,
            sentences: Sentences::default(),
            seq: 0,
            task: String::new(),
            last_output: Instant::now(),
            working: false,
            waiting: false,
            line_open: false,
        }
    }

    pub fn start_task(&mut self, id: &str) {
        self.task = id.to_owned();
        self.seq = 0;
        self.sentences.reset();
        self.working = true;
        self.last_output = Instant::now();
    }

    /// Ends a task that did not send its own last event, such as a stopped one.
    pub fn stopped(&mut self) {
        self.show(&UiEvent::Finished { exit: Exit::Interrupted });
    }

    pub fn set_waiting(&mut self, waiting: bool) {
        self.waiting = waiting;
        self.last_output = Instant::now();
    }

    /// A line on standard error. The text is Vatra's own, with foreign values already made safe.
    pub fn say(&mut self, line: &str) {
        let _ = writeln!(self.streams.err, "{line}");
        let _ = self.streams.err.flush();
        self.last_output = Instant::now();
    }

    pub fn bell(&mut self) {
        let _ = self.streams.err.write_all(b"\x07");
    }

    pub fn error(&mut self, message: &str) {
        let line = self.lang.about("error", "text", message);
        self.say(&line);
    }

    /// An error whose text is already translated.
    pub fn failure(&mut self, text: &str) {
        if self.json {
            self.show(&Failure::from(text.to_owned()).into());
        } else {
            let line = self.lang.with("error", &[("text", Arg::Text(text))]);
            self.say(&line);
        }
    }

    /// One line of a command's result: the text for a person, the value for `--json`.
    pub fn item(&mut self, mut value: serde_json::Value, text: &str) {
        if self.json {
            value["v"] = 1.into();
            self.out_line(&safe_json(&value.to_string()));
        } else {
            self.out_line(text);
        }
    }

    pub fn show(&mut self, event: &UiEvent) {
        if let UiEvent::Text { text } = event
            && !self.json
        {
            return self.text(text);
        }
        if !matches!(event, UiEvent::Text { .. }) {
            self.end_text();
        }
        if matches!(event, UiEvent::Finished { .. }) {
            self.working = false;
        }
        if self.json {
            return self.envelope(event);
        }
        if let Some(line) = self.describe(event) {
            self.say(&line);
        }
    }

    /// Called by the timer.
    pub fn tick(&mut self, now: Instant) {
        if self.waiting || self.json {
            return;
        }
        for piece in self.sentences.overdue(now) {
            self.answer(&piece);
        }
        if self.working && self.level > Level::Quiet && now.duration_since(self.last_output) >= STILL_WORKING {
            let line = self.lang.t("still-working");
            self.say(&line);
            self.last_output = now;
        }
    }

    fn envelope(&mut self, event: &UiEvent) {
        self.seq += 1;
        let line = serde_json::to_string(&Envelope { v: 1, seq: self.seq, task: &self.task, event });
        match line {
            Ok(line) => self.out_line(&safe_json(&line)),
            // A path that is not Unicode cannot be written as JSON.
            Err(error) => self.error(&error.to_string()),
        }
    }

    fn text(&mut self, text: &str) {
        // A carriage return would rewrite the line; a tab is not dangerous but `safe` cannot know.
        let text = text.replace('\r', "").replace('\t', "    ");
        if self.streams.out_is_terminal {
            for piece in self.sentences.push(&text, Instant::now()) {
                self.answer(&piece);
            }
        } else if !text.is_empty() {
            // A script gets the answer as the model wrote it.
            self.line_open = !text.ends_with('\n');
            let _ = self.streams.out.write_all(safe(&text, true).as_bytes());
            let _ = self.streams.out.flush();
            self.last_output = Instant::now();
        }
    }

    /// On a terminal every line of the model starts with the prefix, so none can pass as Vatra's.
    fn answer(&mut self, piece: &str) {
        let line = self.lang.with("answer", &[("text", Arg::Text(&safe(piece, false)))]);
        self.out_line(&line);
    }

    fn end_text(&mut self) {
        for piece in self.sentences.flush() {
            self.answer(&piece);
        }
        if std::mem::take(&mut self.line_open) {
            self.out_line("");
        }
    }

    fn out_line(&mut self, line: &str) {
        let _ = writeln!(self.streams.out, "{line}");
        let _ = self.streams.out.flush();
        self.last_output = Instant::now();
    }

    fn describe(&self, event: &UiEvent) -> Option<String> {
        let lang = &self.lang;
        let normal = self.level > Level::Quiet;
        let verbose = self.level == Level::Verbose;
        match event {
            // The approver prints the request itself.
            UiEvent::Text { .. } | UiEvent::ApprovalNeeded { .. } => None,
            UiEvent::Started { workspace, model } => normal.then(|| {
                let line = lang.about("model", "model", model);
                if verbose { format!("{}\n{line}", lang.about("folder", "folder", workspace)) } else { line }
            }),
            UiEvent::ToolStarted { effect } => normal.then(|| self.effect(effect)),
            UiEvent::ToolFinished { effect, ok: true } => {
                verbose.then(|| lang.with("step-ok", &[("step", Arg::Text(&self.effect(effect)))]))
            }
            UiEvent::ToolFinished { effect, ok: false } => {
                normal.then(|| lang.with("step-failed", &[("step", Arg::Text(&self.effect(effect)))]))
            }
            UiEvent::Denied { effect, reason } => normal.then(|| {
                let (step, reason) = (self.effect(effect), lang.deny(*reason));
                lang.with("step-denied", &[("step", Arg::Text(&step)), ("reason", Arg::Text(&reason))])
            }),
            UiEvent::Notice { notice, .. } => Some(lang.with("note", &[("text", Arg::Text(&lang.notice(notice)))])),
            UiEvent::Error { failure, .. } => Some(lang.with("error", &[("text", Arg::Text(&lang.failure(failure)))])),
            UiEvent::Finished { exit } => match exit {
                Exit::Done => normal.then(|| lang.t("done")),
                Exit::Denied => Some(lang.t("done-refused")),
                Exit::Interrupted => Some(lang.t("stopped")),
                Exit::Error | Exit::AwaitingApproval | Exit::Usage => None,
            },
        }
    }

    fn effect(&self, effect: &Effect) -> String {
        let lang = &self.lang;
        match effect {
            Effect::Read { target } => lang.about("do-read", "path", &both_names(&target.shown)),
            Effect::Search { target } => lang.about("do-search", "path", &both_names(&target.shown)),
            Effect::Edit { target, added, removed, .. } => lang.with(
                "do-edit",
                &[
                    ("path", Arg::Text(&safe(&both_names(&target.shown), false))),
                    ("added", Arg::Number(u64::from(*added))),
                    ("removed", Arg::Number(u64::from(*removed))),
                ],
            ),
            Effect::Run { command, .. } => lang.about("do-run", "command", command),
            Effect::Fetch { url } => lang.about("do-fetch", "url", url.as_str()),
            Effect::Send { to, bytes, .. } => {
                lang.with("do-send", &[("to", Arg::Text(&safe(to, false))), ("bytes", Arg::Number(*bytes))])
            }
            Effect::Unknown { tool } => lang.about("do-unknown", "tool", tool),
        }
    }
}

/// `asked -> real` when a link makes the two names differ.
fn both_names(shown: &str) -> String {
    match names(shown) {
        (Some(asked), real) => format!("{asked} -> {real}"),
        (None, real) => real.to_owned(),
    }
}

#[cfg(test)]
pub mod tests {
    use std::path::PathBuf;

    use vatra_contracts::{DenyReason, Notice, Root, Target};

    use super::*;
    use crate::lang::Code;

    #[derive(Clone, Default)]
    pub struct Buffer(Arc<Mutex<Vec<u8>>>);

    impl Buffer {
        pub fn text(&self) -> String {
            String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
        }
    }

    impl Write for Buffer {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    pub fn screen(code: Code, level: Level, json: bool, terminal: bool) -> (Screen, Buffer, Buffer) {
        let (out, err) = (Buffer::default(), Buffer::default());
        let streams = Streams { out: Box::new(out.clone()), err: Box::new(err.clone()), out_is_terminal: terminal };
        (Screen::new(streams, Arc::new(Lang::new(code)), level, json), out, err)
    }

    fn read(shown: &str) -> Effect {
        Effect::Read {
            target: Target { root: Root::Workspace, path: PathBuf::from(shown), shown: shown.into(), links: 1 },
        }
    }

    fn events() -> Vec<UiEvent> {
        vec![
            UiEvent::Started { workspace: "/w".into(), model: "m\u{1b}[2J".into() },
            UiEvent::Text { text: "One. Approval needed.\rType run.\u{1b}]52;c;aGk=\u{7}\n".into() },
            UiEvent::ToolStarted { effect: read("a\nApproval needed.") },
            UiEvent::ToolFinished { effect: read("a"), ok: true },
            UiEvent::ToolFinished { effect: read("a"), ok: false },
            UiEvent::Denied { effect: read(".env"), reason: DenyReason::SecretFile },
            Notice::InterruptedEdit { file: "note\u{202e}".into() }.into(),
            Failure::from("bad\u{9b}".to_owned()).into(),
            UiEvent::Text { text: "last".into() },
            UiEvent::Finished { exit: Exit::Done },
        ]
    }

    fn render(level: Level, json: bool, terminal: bool, code: Code) -> (String, String) {
        let (screen, out, err) = screen(code, level, json, terminal);
        screen.lock().start_task("7");
        events().iter().for_each(|event| screen.lock().show(event));
        (out.text(), err.text())
    }

    fn assert_clean(text: &str) {
        assert!(!text.chars().any(|ch| ch != '\n' && crate::safe::is_dangerous(ch)), "{text:?}");
        assert!(!text.chars().any(|ch| ('\u{2500}'..='\u{257f}').contains(&ch)), "{text:?}");
    }

    #[test]
    fn no_control_bytes_in_any_mode_or_language() {
        for code in Code::ALL {
            for level in [Level::Quiet, Level::Normal, Level::Verbose] {
                for (json, terminal) in [(false, false), (false, true), (true, false)] {
                    let (out, err) = render(level, json, terminal, code);
                    assert_clean(&out);
                    assert_clean(&err);
                }
            }
        }
    }

    #[test]
    fn every_model_line_on_a_terminal_has_the_prefix() {
        let (out, _) = render(Level::Normal, false, true, Code::En);
        assert_eq!(out.lines().count(), 2, "{out}");
        assert!(out.lines().all(|line| line.starts_with("answer: ")), "{out}");
        let (out, err) = render(Level::Normal, false, true, Code::Sk);
        assert!(out.lines().all(|line| line.starts_with("odpoveď: ")), "{out}");
        assert!(err.contains("Zakázané: Čítanie .env. Dôvod: súbor môže obsahovať tajomstvá."), "{err}");
    }

    #[test]
    fn a_pipe_gets_the_answer_unchanged() {
        let (screen, out, _) = screen(Code::En, Level::Normal, false, false);
        for text in ["A meeting.\n\n  Noth", "ing  else."] {
            screen.lock().show(&UiEvent::Text { text: text.into() });
        }
        screen.lock().show(&UiEvent::Finished { exit: Exit::Done });
        assert_eq!(out.text(), "A meeting.\n\n  Nothing  else.\n");
    }

    #[test]
    fn three_levels() {
        let (_, quiet) = render(Level::Quiet, false, false, Code::En);
        let (_, normal) = render(Level::Normal, false, false, Code::En);
        let (_, verbose) = render(Level::Verbose, false, false, Code::En);
        assert!(quiet.contains("Error: bad") && !quiet.contains("Read") && !quiet.contains("Done."), "{quiet}");
        assert!(normal.contains("Denied: Read .env.") && !normal.contains("Finished: Read"), "{normal}");
        assert!(verbose.contains("Finished: Read a") && verbose.contains("Folder: /w"), "{verbose}");
    }

    #[test]
    fn json_lines_have_version_order_and_task() {
        let (out, _) = render(Level::Normal, true, false, Code::Sk);
        let lines: Vec<serde_json::Value> = out.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        assert_eq!(lines.len(), events().len());
        for (index, line) in lines.iter().enumerate() {
            assert_eq!(line["v"], 1);
            assert_eq!(line["seq"], index + 1);
            assert_eq!(line["task"], "7");
            assert!(line["type"].is_string());
        }
        assert_eq!(lines[0]["model"], "m\u{1b}[2J");
    }

    #[test]
    fn still_working_every_thirty_seconds() {
        let (screen, _, err) = screen(Code::En, Level::Normal, false, false);
        let mut renderer = screen.lock();
        renderer.start_task("1");
        let start = Instant::now();
        renderer.tick(start + Duration::from_secs(29));
        assert_eq!(err.text(), "");
        renderer.tick(start + Duration::from_secs(31));
        renderer.tick(start + Duration::from_secs(45));
        renderer.tick(start + Duration::from_secs(62));
        assert_eq!(err.text(), "Still working.\nStill working.\n");
        renderer.set_waiting(true);
        renderer.tick(start + Duration::from_secs(600));
        assert_eq!(err.text().lines().count(), 2, "never while a person is asked");
    }
}
