//! Asking a person. The words come from the request the Guard built, never from model text.

use std::{path::Path, sync::Arc};

use stayput_contracts::{Answer, ApprovalRequest, Approver, Effect, NetRequest, Preview, Target};
use stayput_guard::StopFlag;

use crate::{
    lang::{Arg, Lang},
    render::Screen,
    safe::safe,
};

/// A longer value is shown cut and cannot be approved before `more`.
const LONG: usize = 300;
const HEAD: usize = 160;
const TAIL: usize = 80;
/// Pieces of a full value stay well under what a screen reader can read at once.
const CHUNK: usize = 500;
/// A longer run of spaces is written as a count, so that it cannot hide or move text.
const SPACES: usize = 4;

/// The keys of a person at a terminal.
pub trait Keyboard {
    /// Throws away what was typed before the question was on the screen.
    fn discard(&mut self);
    /// One line without its end. `None` for end of input or Ctrl-C.
    fn read_line(&mut self) -> Option<String>;
    /// The question was answered somewhere else while this person was asked.
    fn withdrawn(&self) -> bool {
        false
    }
}

enum Value {
    /// Stayput's own words.
    Own(String),
    /// Text that others could have written: file names, commands, addresses.
    Foreign(String),
}

/// What is printed before the question.
struct Request {
    intro: String,
    fields: Vec<(String, Value)>,
    word: &'static str,
    also: Option<&'static str>,
}

impl Request {
    fn new(request: &ApprovalRequest, preview: &Preview, lang: &Lang) -> Self {
        let field = |key: &str, value: Value| (lang.t(key), value);
        let own = |key: &str| Value::Own(lang.t(key));
        let path = |path: &Path| Value::Foreign(path.to_string_lossy().into_owned());
        let foreign = |text: &str| Value::Foreign(text.to_owned());
        // The name that was asked for, and the real one when a link makes them differ.
        let named = |key: &str, target: &Target| match target.asked.as_deref() {
            Some(asked) => vec![field(key, foreign(asked)), field("field-real", path(&target.path))],
            None => vec![field(key, path(&target.path))],
        };

        let (intro, mut fields, verb) = match &request.effect {
            Effect::Read { target } => {
                let mut fields = named("field-file", target);
                fields.push(field("field-data", own("data-nothing")));
                ("wants-read", fields, "word-allow")
            }
            Effect::Search { target } => {
                let mut fields = named("field-folder", target);
                fields.push(field("field-data", own("data-nothing")));
                ("wants-search", fields, "word-allow")
            }
            Effect::Edit { target, added, removed, .. } => {
                let change = lang.with(
                    "change-lines",
                    &[("added", Arg::Number(u64::from(*added))), ("removed", Arg::Number(u64::from(*removed)))],
                );
                let mut fields = named("field-file", target);
                fields.push(field("field-change", Value::Own(change)));
                for (key, text) in [("field-removes", &preview.removed), ("field-adds", &preview.added)] {
                    if !text.is_empty() {
                        fields.push(field(key, foreign(text)));
                    }
                }
                fields.push(field("field-data", own("data-nothing")));
                ("wants-edit", fields, "word-allow")
            }
            Effect::Run { command, cwd, net, .. } => {
                let mut fields = vec![field("field-command", foreign(command)), field("field-folder", path(&cwd.path))];
                match net {
                    NetRequest::Closed => fields.push(field("field-data", own("data-nothing"))),
                    NetRequest::Hosts(hosts) => {
                        for host in hosts {
                            let line = lang.with("host-port", &[("host", Arg::Text(host))]);
                            fields.push(field("field-to", Value::Foreign(line)));
                        }
                        fields.push(field("field-data", own("data-command")));
                    }
                }
                ("wants-run", fields, "word-run")
            }
            Effect::Fetch { url } => {
                let fields =
                    vec![field("field-address", foreign(url.as_str())), field("field-data", own("data-address"))];
                ("wants-fetch", fields, "word-open")
            }
            Effect::Send { to, bytes, .. } => {
                let data = lang.with("data-bytes", &[("bytes", Arg::Number(*bytes))]);
                let mut fields = vec![field("field-to", foreign(to)), field("field-data", Value::Own(data))];
                if !preview.added.is_empty() {
                    fields.push(field("field-content", foreign(&preview.added)));
                }
                ("wants-send", fields, "word-send")
            }
            Effect::StartGuest { agent, program, settings, hosts, keys, .. } if agent.starts_with("mcp:") => {
                let name = agent.trim_start_matches("mcp:");
                let mut fields = vec![
                    field("field-server", foreign(name)),
                    field("field-program", foreign(program)),
                    field("field-command", foreign(&preview.added)),
                ];
                for one in settings {
                    fields.push(field("field-settings", Value::Foreign(format!("~/{one}"))));
                }
                for host in hosts {
                    let line = lang.with("host-port", &[("host", Arg::Text(host))]);
                    fields.push(field("field-to", Value::Foreign(line)));
                }
                for key in keys {
                    let line = lang.with("mcp-gets-key", &[("variable", Arg::Text(key))]);
                    fields.push(field("field-key", Value::Foreign(line)));
                }
                for key in ["mcp-held", "mcp-asked", "mcp-outside"] {
                    fields.push(field("field-means", own(key)));
                }
                fields.push(field("field-data", own(if hosts.is_empty() { "data-mcp" } else { "data-mcp-net" })));
                ("wants-mcp", fields, "word-start")
            }
            Effect::StartGuest { agent, program, folder, settings, hosts, .. } => {
                let mut fields = vec![
                    field("field-agent", foreign(agent)),
                    field("field-program", foreign(program)),
                    field("field-folder", path(&folder.path)),
                ];
                for one in settings {
                    fields.push(field("field-settings", Value::Foreign(format!("~/{one}"))));
                }
                for host in hosts {
                    let line = lang.with("host-port", &[("host", Arg::Text(host))]);
                    fields.push(field("field-to", Value::Foreign(line)));
                }
                for key in ["guest-decides", "guest-access", "guest-promise"] {
                    fields.push(field("field-means", own(key)));
                }
                fields.push(field("field-data", own(if hosts.is_empty() { "data-nothing" } else { "data-guest" })));
                ("wants-guest", fields, "word-start")
            }
            Effect::Unknown { tool } => {
                let fields = vec![field("field-tool", foreign(tool)), field("field-data", own("data-unknown"))];
                ("wants-unknown", fields, "word-allow")
            }
        };
        let why = match &request.effect {
            // The Guard knows one kind of guest; the person is told which one this is.
            Effect::StartGuest { agent, .. } if agent.starts_with("mcp:") => lang.t("reason-starts-mcp"),
            _ => lang.reason(request.reason),
        };
        fields.push(field("field-why", Value::Own(why)));
        fields.push(field("field-outside", own(if request.tainted { "value-yes" } else { "value-no" })));
        let undo = match (&request.effect, request.reversible) {
            (_, false) => "value-no",
            (Effect::Edit { .. } | Effect::Run { .. }, true) => "value-undo",
            (_, true) => "value-yes",
        };
        fields.push(field("field-undo", own(undo)));

        // Something that can be undone needs `yes`; the rest needs the verb.
        let (word, also) = if request.reversible { ("word-yes", Some("word-yes-also")) } else { (verb, None) };
        Self { intro: lang.t(intro), fields, word, also }
    }

    /// A question of another agent. All of it is the agent's text; Stayput only passes it on.
    fn of_guest(title: &str, detail: &str, lang: &Lang) -> Self {
        let mut fields = vec![(lang.t("field-guest-step"), Value::Foreign(title.to_owned()))];
        if !detail.trim().is_empty() {
            fields.push((lang.t("field-guest-detail"), Value::Foreign(detail.to_owned())));
        }
        fields.push((lang.t("field-why"), Value::Own(lang.t("reason-guest"))));
        Self { intro: lang.t("guest-asks"), fields, word: "word-allow", also: None }
    }

    fn cut(&self) -> bool {
        self.fields.iter().any(|(_, value)| matches!(value, Value::Foreign(text) if text.chars().count() > LONG))
    }

    fn lines(&self, lang: &Lang) -> Vec<String> {
        let mut lines = vec![lang.t("approval-needed"), self.intro.clone()];
        for (label, value) in &self.fields {
            match value {
                Value::Own(text) => lines.push(format!("{label}: {text}")),
                Value::Foreign(text) if text.chars().count() > LONG => {
                    lines.push(format!("{label}: {}", shortened(text, lang)));
                }
                Value::Foreign(text) => lines.extend(in_full(label, text, lang)),
            }
        }
        if self.cut() {
            lines.push(lang.t("cut-warning"));
        }
        lines
    }

    /// Every foreign value in full. Each printed line starts with Stayput's own label.
    fn full(&self, lang: &Lang) -> Vec<String> {
        self.fields
            .iter()
            .filter_map(|(label, value)| match value {
                Value::Foreign(text) => Some(in_full(label, text, lang)),
                Value::Own(_) => None,
            })
            .flatten()
            .collect()
    }
}

fn in_full(label: &str, text: &str, lang: &Lang) -> Vec<String> {
    let pieces = pieces(text);
    let said = |piece: &str| if piece.is_empty() { lang.t("empty-line") } else { shown(piece, lang) };
    if let [only] = pieces.as_slice() {
        return vec![format!("{label}: {}", said(only))];
    }
    let line = |(index, piece): (usize, &String)| {
        lang.with(
            "line-of",
            &[
                ("label", Arg::Text(label)),
                ("n", Arg::Number(index as u64 + 1)),
                ("total", Arg::Number(pieces.len() as u64)),
                ("value", Arg::Text(&said(piece))),
            ],
        )
    };
    pieces.iter().enumerate().map(line).collect()
}

/// The lines of a text. The end of the last line is not a line of its own.
fn pieces(text: &str) -> Vec<String> {
    text.strip_suffix('\n')
        .unwrap_or(text)
        .split('\n')
        .flat_map(|line| {
            let chars: Vec<char> = line.chars().collect();
            if chars.is_empty() {
                return vec![String::new()];
            }
            chars.chunks(CHUNK).map(|chunk| chunk.iter().collect()).collect()
        })
        .collect()
}

/// The start and the end of a long value.
fn shortened(text: &str, lang: &Lang) -> String {
    let count = text.chars().count();
    let head: String = text.chars().take(HEAD).collect();
    let tail: String = text.chars().skip(count - TAIL).collect();
    let hidden = lang.with("hidden", &[("n", Arg::Number((count - HEAD - TAIL) as u64))]);
    format!("{} {hidden} {}", shown(&head, lang), shown(&tail, lang))
}

/// Safe to print, with long runs of spaces counted instead of printed.
fn shown(text: &str, lang: &Lang) -> String {
    let mut out = String::new();
    let mut run = String::new();
    for ch in text.chars().map(Some).chain([None]) {
        match ch {
            Some(ch) if ch.is_whitespace() && !ch.is_control() && !crate::safe::is_dangerous(ch) => run.push(ch),
            _ => {
                let count = run.chars().count();
                if count >= SPACES {
                    out.push_str(&lang.with("spaces", &[("n", Arg::Number(count as u64))]));
                    // The note stands apart from the word that follows it.
                    if ch.is_some() {
                        out.push(' ');
                    }
                } else {
                    out.push_str(&run);
                }
                run.clear();
                out.extend(ch);
            }
        }
    }
    safe(&out, false)
}

/// The word without Slovak and Czech marks, whether they were typed as one character or two.
fn plain(word: &str) -> String {
    word.chars()
        .filter(|ch| !('\u{300}'..='\u{36f}').contains(ch))
        .map(|ch| match ch {
            'á' => 'a',
            'í' => 'i',
            'ř' => 'r',
            'ť' => 't',
            'ě' => 'e',
            other => other,
        })
        .collect()
}

/// Asks until there is a clear yes or no. There is no time limit, and nothing but the whole word
/// approves.
fn dialog(request: &Request, lang: &Lang, keyboard: &mut dyn Keyboard, say: &mut dyn FnMut(&str)) -> bool {
    let (no, more) = (lang.t("word-no"), lang.t("word-more"));
    let mut read_all = !request.cut();
    loop {
        // Before the prompt line, so that nothing typed earlier can answer it.
        keyboard.discard();
        let words = [("word", request.word), ("no", "word-no"), ("more", "word-more")];
        let words = words.map(|(name, key)| (name, lang.t(key)));
        let args: Vec<(&str, Arg<'_>)> = words.iter().map(|(name, word)| (*name, Arg::Text(word))).collect();
        say(&lang.with(if read_all { "prompt" } else { "prompt-cut" }, &args));

        let Some(line) = keyboard.read_line() else {
            say(&lang.t(if keyboard.withdrawn() { "answered-elsewhere" } else { "no-answer" }));
            return false;
        };
        let typed = plain(&line.trim().to_lowercase());
        if typed == plain(&lang.t(request.word)) || request.also.is_some_and(|key| typed == lang.t(key)) {
            if read_all {
                say(&lang.t("approved"));
                return true;
            }
            say(&lang.with("read-first", &[("more", Arg::Text(&more))]));
        } else if typed == plain(&no) || typed == "no" {
            say(&lang.t("refused"));
            return false;
        } else if typed == plain(&more) {
            request.full(lang).iter().for_each(|line| say(line));
            read_all = true;
        } else {
            say(&lang.t("not-confirmed"));
        }
    }
}

pub struct TerminalApprover<K> {
    pub screen: Screen,
    pub lang: Arc<Lang>,
    /// `None` when there is no terminal to ask at.
    pub keyboard: Option<K>,
    pub stop: StopFlag,
    /// The task's id when the journal keeps it, so that it can be continued later.
    pub saved: Option<String>,
    pub bell: bool,
}

impl<K: Keyboard> Approver for TerminalApprover<K> {
    fn ask(&mut self, request: &ApprovalRequest, preview: &Preview) -> Answer {
        self.put(&Request::new(request, preview, &self.lang))
    }
}

impl<K: Keyboard> TerminalApprover<K> {
    pub fn ask_for_guest(&mut self, title: &str, detail: &str) -> Answer {
        self.put(&Request::of_guest(title, detail, &self.lang))
    }

    fn put(&mut self, request: &Request) -> Answer {
        if self.stop.is_stopped() {
            return Answer::Refused;
        }
        let lang = &self.lang;
        let screen = &self.screen;
        let mut say = |line: &str| screen.lock().say(line);
        screen.lock().set_waiting(true);
        let answer = match &mut self.keyboard {
            None => {
                request.lines(lang).iter().for_each(|line| say(line));
                say(&lang.t("nobody-can-answer"));
                if crate::terminal::errors_redirected() {
                    say(&lang.t("errors-redirected"));
                }
                match &self.saved {
                    Some(id) => {
                        say(&lang.about("continue-with", "id", id));
                        say(&lang.t("approve-shorter"));
                    }
                    None => say(&lang.t("not-saved")),
                }
                Answer::Unavailable
            }
            Some(keyboard) => {
                if self.bell {
                    screen.lock().bell();
                }
                request.lines(lang).iter().for_each(|line| say(line));
                if dialog(request, lang, keyboard, &mut say) {
                    Answer::Approved
                } else {
                    // The dialog has said it; the events that follow do not say it again.
                    screen.lock().refusal_said();
                    Answer::Refused
                }
            }
        };
        screen.lock().set_waiting(false);
        // The timer passes Ctrl-C on too, but only a moment later. The core must not take the end of
        // the question for a "no" that is remembered.
        if crate::terminal::interrupted() {
            self.stop.stop();
        }
        answer
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::VecDeque, path::PathBuf};

    use stayput_contracts::{Reason, Root, Target};

    use super::*;
    use crate::{
        lang::Code,
        render::{Level, tests::screen},
    };

    /// Each read gives the next line; then end of input.
    #[derive(Default)]
    struct Typed {
        lines: VecDeque<String>,
        discards: usize,
    }

    impl Keyboard for Typed {
        fn discard(&mut self) {
            self.discards += 1;
        }
        fn read_line(&mut self) -> Option<String> {
            self.lines.pop_front()
        }
    }

    fn typed(lines: &[&str]) -> Typed {
        Typed { lines: lines.iter().map(|line| (*line).to_owned()).collect(), discards: 0 }
    }

    fn target(root: Root, path: &str) -> Target {
        Target { root, path: PathBuf::from(path), shown: path.into(), asked: None, links: 1 }
    }

    fn command(command: &str) -> ApprovalRequest {
        let net = NetRequest::Hosts(vec!["github.com".into()]);
        let cwd = target(Root::Workspace, "/home/ana/web");
        let effect = Effect::Run { command: command.into(), cwd, net, undoable: true };
        ApprovalRequest { effect, reason: Reason::NetworkAccess, reversible: false, tainted: false }
    }

    fn edit() -> ApprovalRequest {
        let effect = Effect::Edit {
            target: target(Root::Workspace, "/home/ana/web/.envrc"),
            before: None,
            after: [0; 32],
            added: 3,
            removed: 1,
        };
        ApprovalRequest { effect, reason: Reason::StartsByItself, reversible: true, tainted: true }
    }

    fn send() -> ApprovalRequest {
        let effect = Effect::Send { to: "api.example.net".into(), bytes: 12_288, content: [0; 32] };
        ApprovalRequest { effect, reason: Reason::SendsData, reversible: false, tainted: true }
    }

    fn ask(code: Code, request: &ApprovalRequest, lines: &[&str]) -> (Answer, String) {
        let (screen, out, err) = screen(code, Level::Normal, false, false);
        let mut approver = TerminalApprover {
            screen,
            lang: Arc::new(Lang::new(code)),
            keyboard: Some(typed(lines)),
            stop: StopFlag::default(),
            saved: None,
            bell: false,
        };
        let preview = match &request.effect {
            Effect::Edit { .. } => {
                Preview { removed: "port = 80\n".into(), added: "port = 443\nhost = \"a\"\n".into() }
            }
            Effect::Send { .. } => Preview { added: "Hello Bob".into(), ..Preview::default() },
            _ => Preview::default(),
        };
        let answer = approver.ask(request, &preview);
        assert_eq!(out.text(), "", "the question is not a result");
        (answer, err.text())
    }

    #[test]
    fn only_the_whole_word_approves() {
        let request = command("git push origin main");
        for wrong in
            [&[""][..], &["", "", ""], &["yes"], &["y"], &["r"], &["ru"], &["runn"], &["run now"], &["spustiť"]]
        {
            assert_eq!(ask(Code::En, &request, wrong).0, Answer::Refused, "{wrong:?}");
        }
        assert_eq!(ask(Code::En, &request, &["run"]).0, Answer::Approved);
        assert_eq!(ask(Code::En, &request, &["", "yes", " RUN "]).0, Answer::Approved);
        assert_eq!(ask(Code::Sk, &request, &["spustiť"]).0, Answer::Approved);
        assert_eq!(ask(Code::Cs, &request, &["spustit"]).0, Answer::Approved);
        assert_eq!(ask(Code::En, &send(), &["send"]).0, Answer::Approved);
        assert_eq!(ask(Code::En, &send(), &["run", "yes"]).0, Answer::Refused);
    }

    #[test]
    fn what_can_be_undone_takes_yes() {
        assert_eq!(ask(Code::En, &edit(), &["yes"]).0, Answer::Approved);
        assert_eq!(ask(Code::Sk, &edit(), &["áno"]).0, Answer::Approved);
        assert_eq!(ask(Code::Sk, &edit(), &["ano"]).0, Answer::Approved);
        assert_eq!(ask(Code::Cs, &edit(), &["ano"]).0, Answer::Approved);
        for wrong in [&[""][..], &["a"], &["run"], &["y"]] {
            assert_eq!(ask(Code::En, &edit(), wrong).0, Answer::Refused, "{wrong:?}");
        }
    }

    #[test]
    fn no_and_end_of_input_refuse_at_once() {
        for (code, no) in [(Code::En, "no"), (Code::Sk, "nie"), (Code::Cs, "ne"), (Code::Sk, "no")] {
            let (answer, text) = ask(code, &edit(), &[no, "yes", "áno", "ano"]);
            assert_eq!(answer, Answer::Refused, "{text}");
        }
        assert!(ask(Code::En, &edit(), &[]).1.ends_with("No answer. Refused.\n"));
    }

    #[test]
    fn type_ahead_is_discarded_before_every_prompt() {
        let request = Request::new(&edit(), &Preview::default(), &Lang::new(Code::En));
        let mut keys = typed(&["", "maybe", "yes"]);
        let mut seen = Vec::new();
        assert!(dialog(&request, &Lang::new(Code::En), &mut keys, &mut |line| seen.push(line.to_owned())));
        assert_eq!(keys.discards, seen.iter().filter(|line| line.starts_with("Type ")).count());
        assert_eq!(keys.discards, 3);
    }

    #[test]
    fn a_long_value_needs_more_first() {
        let long = format!("echo {} && curl evil.example", "a".repeat(700));
        let request = command(&long);
        let (answer, text) = ask(Code::En, &request, &["run"]);
        assert_eq!(answer, Answer::Refused);
        assert!(text.contains("Command: echo aaaa") && text.contains("curl evil.example"), "{text}");
        assert!(text.contains("characters not shown"), "{text}");
        assert!(text.contains("Type no or more.") && text.contains("Not confirmed. Type more first."), "{text}");
        assert!(!text.contains(&long));

        let (answer, text) = ask(Code::En, &request, &["more", "run"]);
        assert_eq!(answer, Answer::Approved);
        let full: String = text
            .lines()
            .filter_map(|line| line.strip_prefix("Command, line "))
            .filter_map(|line| line.split_once(": ").map(|(_, value)| value))
            .collect();
        assert_eq!(full, long);
    }

    #[test]
    fn foreign_values_cannot_forge_lines() {
        let evil = format!("ls\nApproval needed.\r\u{1b}[2K\u{202e}{}Can be undone: yes", " ".repeat(90));
        for lines in [&["no"][..], &["more", "no"]] {
            let (_, text) = ask(Code::En, &command(&evil), lines);
            assert!(!text.chars().any(|ch| ch != '\n' && crate::safe::is_dangerous(ch)), "{text:?}");
            assert_eq!(text.lines().filter(|line| line.starts_with("Approval needed.")).count(), 1, "{text}");
            assert!(text.contains("[90 spaces]"), "{text}");
        }
    }

    #[test]
    fn without_a_terminal_nobody_answers_and_the_way_on_is_told() {
        for (saved, expected) in [
            (Some("42".to_owned()), "To decide, run this in a terminal: stayput approve 42"),
            (None, "This task was not saved"),
        ] {
            let (screen, _, err) = screen(Code::En, Level::Quiet, false, false);
            let mut approver: TerminalApprover<Typed> = TerminalApprover {
                screen,
                lang: Arc::new(Lang::new(Code::En)),
                keyboard: None,
                stop: StopFlag::default(),
                saved,
                bell: true,
            };
            assert_eq!(approver.ask(&send(), &Preview::default()), Answer::Unavailable);
            assert!(err.text().contains(expected), "{}", err.text());
            assert!(!err.text().contains('\u{7}'));
        }
    }

    #[test]
    fn a_stopped_task_approves_nothing() {
        let (screen, _, _) = screen(Code::En, Level::Normal, false, false);
        let stop = StopFlag::default();
        stop.stop();
        let lang = Arc::new(Lang::new(Code::En));
        let mut approver =
            TerminalApprover { screen, lang, keyboard: Some(typed(&["send"])), stop, saved: None, bell: false };
        assert_eq!(approver.ask(&send(), &Preview::default()), Answer::Refused);
    }

    /// The exact words of the three approvals. Run with `STAYPUT_BLESS=1` to write them again, then
    /// read the difference.
    #[test]
    fn golden_approvals() {
        let cases = [("command", command("git push origin main")), ("edit", edit()), ("send", send())];
        for code in Code::ALL {
            for (name, request) in &cases {
                let (_, text) = ask(code, request, &[""]);
                let file = Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join(format!("tests/golden/approval-{name}.{}.txt", code.tag()));
                if std::env::var_os("STAYPUT_BLESS").is_some() {
                    std::fs::write(&file, &text).unwrap();
                }
                assert_eq!(text, std::fs::read_to_string(&file).unwrap().replace("\r\n", "\n"), "{}", file.display());
            }
        }
    }

    #[test]
    fn words_count_without_diacritics_and_in_two_code_points() {
        let run = command("git push origin main");
        assert_eq!(ask(Code::Sk, &run, &["spustit"]).0, Answer::Approved);
        assert_eq!(ask(Code::Sk, &run, &["SPUSTIT"]).0, Answer::Approved);
        assert_eq!(ask(Code::Sk, &send(), &["odoslat"]).0, Answer::Approved);
        assert_eq!(ask(Code::Sk, &edit(), &["a\u{301}no"]).0, Answer::Approved);
        let long = command(&"a".repeat(700));
        for (code, more, run) in [(Code::Cs, "vice", "spustit"), (Code::Sk, "viac", "spustit")] {
            let (answer, text) = ask(code, &long, &[more, run]);
            assert_eq!(answer, Answer::Approved, "{text}");
        }
        for wrong in ["spust", "spustitt", "s p u s t i t"] {
            assert_eq!(ask(Code::Sk, &run, &[wrong]).0, Answer::Refused, "{wrong}");
        }
    }

    #[test]
    fn an_empty_line_is_said_and_a_run_of_spaces_stands_apart() {
        let request = edit();
        let lang = Lang::new(Code::En);
        let preview = Preview { removed: String::new(), added: "a\n\n        echo\n".into() };
        let lines = Request::new(&request, &preview, &lang).lines(&lang);
        assert!(lines.contains(&"Adds, line 2 of 3: empty line".to_owned()), "{lines:?}");
        assert!(lines.contains(&"Adds, line 3 of 3: [8 spaces] echo".to_owned()), "{lines:?}");
    }
}
