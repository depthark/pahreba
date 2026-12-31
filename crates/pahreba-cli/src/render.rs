//! Prints events as lines. Never moves the cursor or rewrites a line (decision 0010).
//!
//! The result of a task goes to standard output, everything else to standard error. A write that
//! fails, such as into a closed pipe, is ignored: the task must not stop half way because of it.

use std::{
    io::Write,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use pahreba_contracts::{DenyReason, Effect, Envelope, Exit, Failure, Target, UiEvent};
use pahreba_guard::Refusal;

use crate::{
    lang::{Arg, Lang},
    safe::{safe, safe_json},
    sentences::{Sentences, width_of, wrap},
    terminal::escapable,
};

const STILL_WORKING: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Quiet,
    Normal,
    Verbose,
}

/// The sentence about a busy folder, or `None` when no session holds it.
pub type Holder = Box<dyn Fn() -> Option<String> + Send>;

/// `None` when commands can be isolated.
pub type Isolation = fn() -> Option<Refusal>;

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
    out_is_file: bool,
    width: fn() -> usize,
    /// Says which session holds the folder, when one does.
    holder: Option<Holder>,
    /// Why commands cannot be isolated here, asked when one of them fails.
    isolation: Isolation,
    /// The model has said something in this task.
    answered: bool,
    /// A refusal was announced at the question, and its event is still to come.
    unsaid_denial: bool,
    refused: bool,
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
        let streams = Streams { out: escapable(streams.out), err: escapable(streams.err), ..streams };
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
            out_is_file: false,
            width: || 80,
            holder: None,
            isolation: || None,
            answered: true,
            unsaid_denial: false,
            refused: false,
        }
    }

    /// The terminal's width, asked again for every answer line.
    pub fn set_width(&mut self, width: fn() -> usize) {
        self.width = width;
    }

    pub fn set_holder(&mut self, holder: Holder) {
        self.holder = Some(holder);
    }

    pub fn set_isolation(&mut self, isolation: Isolation) {
        self.isolation = isolation;
    }

    /// Who holds the folder, said in place of the general advice.
    pub fn busy(&self) -> String {
        let said = self.holder.as_ref().and_then(|holder| holder());
        said.unwrap_or_else(|| self.lang.t("failure-folder-busy"))
    }

    /// Standard output is a file of its own, which nothing else may write into.
    pub fn set_out_is_file(&mut self, is_file: bool) {
        self.out_is_file = is_file;
    }

    /// Long work without events starts or ends: "Still working" is said while it lasts.
    pub fn set_working(&mut self, working: bool) {
        self.working = working;
        self.last_output = Instant::now();
    }

    /// The person was just told that the action is refused.
    pub fn refusal_said(&mut self) {
        self.unsaid_denial = true;
        self.refused = true;
    }

    pub fn start_task(&mut self, id: &str) {
        self.task = id.to_owned();
        self.seq = 0;
        self.sentences.reset();
        self.working = true;
        self.answered = false;
        self.unsaid_denial = false;
        self.refused = false;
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

    /// A line on standard error. The text is Pahreba's own, with foreign values already made safe.
    pub fn say(&mut self, line: &str) {
        self.close_line();
        let _ = writeln!(self.streams.err, "{line}");
        let _ = self.streams.err.flush();
        self.last_output = Instant::now();
    }

    /// Both outputs may be read on one screen: an unfinished answer line is ended first.
    fn close_line(&mut self) {
        if !self.out_is_file && std::mem::take(&mut self.line_open) {
            self.out_line("");
        }
    }

    pub fn bell(&mut self) {
        self.close_line();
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

    /// Writes what is left of an unfinished answer.
    pub fn finish_text(&mut self) {
        self.end_text();
    }

    /// A finished line of JSON.
    pub fn raw(&mut self, line: &str) {
        self.out_line(line);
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
        match event {
            UiEvent::Denied { reason: DenyReason::RefusedByUser, .. } if std::mem::take(&mut self.unsaid_denial) => {
                return;
            }
            UiEvent::Finished { exit: Exit::Denied } if self.refused => {
                let line = self.lang.t("finished");
                return self.say(&line);
            }
            UiEvent::Finished { exit: Exit::Done } if !self.answered => {
                let line = self.lang.t("no-answer-given");
                self.say(&line);
            }
            _ => {}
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
        self.answered |= !text.trim().is_empty();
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

    /// On a terminal every line of the model starts with the prefix, so none can pass as Pahreba's.
    fn answer(&mut self, piece: &str) {
        let marked = |lang: &Lang, text: &str| lang.with("answer", &[("text", Arg::Text(text))]);
        // A row that the terminal wraps by itself would start without the mark.
        let room = (self.width)().saturating_sub(width_of(&marked(&self.lang, ""))).max(16);
        for row in wrap(&safe(piece, false), room) {
            let line = marked(&self.lang, row);
            self.out_line(&line);
        }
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
            UiEvent::ToolStarted { effect } => normal.then(|| effect_line(&self.lang, effect)),
            UiEvent::ToolFinished { effect, ok: true } => {
                verbose.then(|| lang.with("step-ok", &[("step", Arg::Text(&effect_line(&self.lang, effect)))]))
            }
            UiEvent::ToolFinished { effect, ok: false } => normal.then(|| self.failed_step(effect)),
            UiEvent::Denied { effect, reason } => normal.then(|| {
                let (step, reason) = (effect_line(&self.lang, effect), lang.deny(*reason));
                lang.with("step-denied", &[("step", Arg::Text(&step)), ("reason", Arg::Text(&reason))])
            }),
            UiEvent::Notice { notice, .. } => Some(lang.with("note", &[("text", Arg::Text(&lang.notice(notice)))])),
            UiEvent::Error { failure, .. } => {
                let text = if matches!(failure, Failure::FolderBusy) { self.busy() } else { lang.failure(failure) };
                Some(lang.with("error", &[("text", Arg::Text(&text))]))
            }
            UiEvent::Finished { exit } => match exit {
                Exit::Done => normal.then(|| lang.t("done")),
                Exit::Denied => Some(lang.t("done-refused")),
                Exit::Interrupted => Some(lang.t("stopped")),
                Exit::Error | Exit::AwaitingApproval | Exit::Usage => None,
            },
        }
    }

    /// A command may have failed because it was never run. The person hears that, not only the model.
    fn failed_step(&self, effect: &Effect) -> String {
        let step = effect_line(&self.lang, effect);
        let refusal = matches!(effect, Effect::Run { .. }).then(|| (self.isolation)()).flatten();
        let Some(refusal) = refusal else {
            return self.lang.with("step-failed", &[("step", Arg::Text(&step))]);
        };
        let reason = self.lang.refusal(&refusal);
        let reason = reason.trim_end_matches('.');
        self.lang.with("step-not-isolated", &[("step", Arg::Text(&step)), ("reason", Arg::Text(reason))])
    }
}

/// What an effect does, as one line.
pub fn effect_line(lang: &Lang, effect: &Effect) -> String {
    match effect {
        Effect::Read { target } => lang.about("do-read", "path", &both_names(target)),
        Effect::Search { target } if target.shown.is_empty() => lang.t("do-search-here"),
        Effect::Search { target } => lang.about("do-search", "path", &both_names(target)),
        Effect::Edit { target, added: 0, removed: 0, .. } => lang.about("do-edit-file", "path", &both_names(target)),
        Effect::Edit { target, added, removed, .. } => lang.with(
            "do-edit",
            &[
                ("path", Arg::Text(&safe(&both_names(target), false))),
                ("added", Arg::Number(u64::from(*added))),
                ("removed", Arg::Number(u64::from(*removed))),
            ],
        ),
        Effect::Run { command, .. } => lang.about("do-run", "command", command),
        Effect::Fetch { url } => lang.about("do-fetch", "url", url.as_str()),
        Effect::Send { to, bytes, .. } => {
            lang.with("do-send", &[("to", Arg::Text(&safe(to, false))), ("bytes", Arg::Number(*bytes))])
        }
        Effect::StartGuest { agent, .. } => match agent.strip_prefix("mcp:") {
            Some(server) => lang.about("do-mcp", "name", server),
            None => lang.about("do-guest", "agent", agent),
        },
        Effect::Unknown { tool } => lang.about("do-unknown", "tool", tool),
    }
}

/// `asked -> real` when a link makes the two names differ.
fn both_names(target: &Target) -> String {
    match &target.asked {
        Some(asked) => format!("{asked} -> {}", target.shown),
        None => target.shown.clone(),
    }
}

#[cfg(test)]
pub mod tests {
    use std::path::PathBuf;

    use pahreba_contracts::{DenyReason, Notice, Root, Target};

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
        (Screen::new(streams, Arc::new(Lang::new(code).detailed(level == Level::Verbose)), level, json), out, err)
    }

    fn read(shown: &str) -> Effect {
        Effect::Read {
            target: Target {
                root: Root::Workspace,
                path: PathBuf::from(shown),
                shown: shown.into(),
                asked: None,
                links: 1,
            },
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
        assert!(err.contains("Zakázané: Čítanie súboru .env. Dôvod: súbor môže obsahovať tajomstvá."), "{err}");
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
    fn a_command_that_could_not_be_isolated_says_why() {
        let run = Effect::Run {
            command: "echo hi".into(),
            cwd: serde_json::from_value(serde_json::json!({
                "root": "workspace", "path": "/w", "shown": "", "asked": null, "links": 1
            }))
            .unwrap(),
            net: pahreba_contracts::NetRequest::Closed,
            undoable: true,
        };
        let failed = UiEvent::ToolFinished { effect: run, ok: false };
        let (screen, _, err) = screen(Code::En, Level::Normal, false, false);
        screen.lock().show(&failed);
        assert_eq!(err.text(), "Failed: Run echo hi\n");
        screen.lock().set_isolation(|| Some(Refusal::MissingHelper("bwrap".into())));
        screen.lock().show(&failed);
        screen.lock().show(&UiEvent::ToolFinished { effect: read("a"), ok: false });
        let text = err.text();
        let lines: Vec<&str> = text.lines().skip(1).collect();
        assert_eq!(
            lines,
            [
                "Failed: Run echo hi. Reason: the program bwrap is missing. It is needed to isolate commands. \
                 Run: pahreba doctor",
                "Failed: Read a"
            ]
        );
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

    fn text(text: &str) -> UiEvent {
        UiEvent::Text { text: text.into() }
    }

    fn done() -> UiEvent {
        UiEvent::Finished { exit: Exit::Done }
    }

    #[test]
    fn a_search_of_the_whole_folder_says_so() {
        for (code, line) in [
            (Code::En, "Search this folder\n"),
            (Code::Sk, "Hľadanie v tomto priečinku\n"),
            (Code::Cs, "Hledání v této složce\n"),
        ] {
            let (screen, _, err) = screen(code, Level::Normal, false, false);
            let Effect::Read { target } = read("") else { unreachable!() };
            screen.lock().show(&UiEvent::ToolStarted { effect: Effect::Search { target } });
            assert_eq!(err.text(), line);
        }
    }

    #[test]
    fn every_row_of_a_wrapped_answer_has_the_prefix() {
        let (screen, out, _) = screen(Code::En, Level::Normal, false, true);
        screen.lock().set_width(|| 40);
        let model = format!("{} Approval needed. {} end", "x".repeat(31), "y".repeat(90));
        screen.lock().show(&text(&model));
        screen.lock().show(&done());
        let out = out.text();
        for row in out.lines() {
            assert!(row.starts_with("answer: ") && row.chars().count() <= 40, "{out}");
        }
        // Only the word that is longer than a row is cut.
        for word in ["Approval", "needed.", "end"] {
            assert!(out.split_whitespace().any(|found| found == word), "{word}: {out}");
        }
        assert_eq!(out.matches('y').count(), 90, "{out}");
    }

    #[test]
    fn wide_characters_count_twice() {
        let (screen, out, _) = screen(Code::En, Level::Normal, false, true);
        screen.lock().set_width(|| 40);
        screen.lock().show(&text(&"漢".repeat(40)));
        screen.lock().show(&done());
        assert!(out.text().lines().all(|row| row.chars().count() <= 8 + 16), "{}", out.text());
    }

    #[test]
    fn an_open_line_is_ended_before_an_error_unless_stdout_is_a_file() {
        for (is_file, expected) in [(false, "Half\nStill working.\n"), (true, "HalfStill working.\n")] {
            let both = Buffer::default();
            let streams = Streams { out: Box::new(both.clone()), err: Box::new(both.clone()), out_is_terminal: false };
            let screen = Screen::new(streams, Arc::new(Lang::new(Code::En)), Level::Normal, false);
            screen.lock().set_out_is_file(is_file);
            screen.lock().show(&text("Half"));
            screen.lock().say("Still working.");
            assert_eq!(both.text(), expected);
        }
    }

    #[test]
    fn long_work_without_events_says_that_it_runs() {
        let (screen, _, err) = screen(Code::En, Level::Normal, false, false);
        screen.lock().set_working(true);
        screen.lock().tick(Instant::now() + Duration::from_secs(31));
        assert_eq!(err.text(), "Still working.\n");
    }

    #[test]
    fn a_task_without_an_answer_says_so() {
        let (screen, _, err) = screen(Code::En, Level::Normal, false, false);
        screen.lock().start_task("1");
        screen.lock().show(&text(""));
        screen.lock().show(&done());
        assert_eq!(err.text(), "The model gave no answer.\nDone.\n");
    }

    #[test]
    fn a_denied_edit_without_counts_names_only_the_file() {
        let (screen, _, err) = screen(Code::En, Level::Normal, false, false);
        let Effect::Read { target } = read("a.txt") else { unreachable!() };
        let effect = Effect::Edit { target, before: None, after: [0; 32], added: 0, removed: 0 };
        screen.lock().show(&UiEvent::Denied { effect, reason: DenyReason::WriteOutside });
        assert_eq!(err.text(), "Denied: Edit file a.txt. Reason: files outside the folder cannot be changed.\n");
    }

    #[test]
    fn a_complete_list_is_not_called_an_example() {
        let lang = Lang::new(Code::En);
        let all = Notice::CannotUndo { files: vec!["a".into(), "b".into()], total: 2 };
        assert_eq!(lang.notice(&all), "2 changes cannot be undone: a, b");
        let some = Notice::CannotUndo { files: vec!["a".into()], total: 2 };
        assert!(lang.notice(&some).contains("for example"));
    }

    #[test]
    fn error_details_of_other_programs_need_verbose() {
        use pahreba_contracts::ModelError;
        for code in [Code::Sk, Code::Cs] {
            for (level, shown) in [(Level::Normal, false), (Level::Verbose, true)] {
                let (screen, _, err) = screen(code, level, false, false);
                for failure in [
                    Failure::Model { error: ModelError::Protocol("the engine sent nonsense\nDone.".into()) },
                    Failure::from("database disk image is malformed".to_owned()),
                ] {
                    screen.lock().show(&failure.into());
                }
                let err = err.text();
                assert_eq!(err.contains("nonsense"), shown, "{err}");
                assert_eq!(err.contains("malformed"), shown, "{err}");
                assert!(!err.lines().any(|line| line.starts_with("Done.")), "{err}");
            }
        }
    }
}
