//! `stayput export`: a conversation as Markdown. Headings are Stayput's; everything that was said or
//! came from a program stands in a fence that it cannot close, so none of it can pass as another's.

use stayput_contracts::{
    Answer, Exit, SessionEvent, SessionInfo, SessionKind, UiEvent,
    session::{GuestStep, Question},
};

use crate::{
    App,
    lang::{Arg, Lang},
    launch::sessions,
    render::effect_line,
    safe::{safe, safe_json},
    sessions::{failed, find, said},
};

pub fn export(app: &App, name: &str) -> Exit {
    let found = find(app, Some(name)).and_then(|info| {
        let history = stayput_host::saved(&sessions(app)?, &info.id).map_err(|error| said(app, &error.to_string()))?;
        Ok((info, history))
    });
    let (info, history) = match found {
        Ok(found) => found,
        Err(message) => return failed(app, &message),
    };
    let mut screen = app.screen.lock();
    if app.options.json {
        history.iter().for_each(|saved| screen.raw(&safe_json(&saved.line)));
        return Exit::Done;
    }
    let events = history.into_iter().map(|saved| saved.event);
    markdown(&app.lang, &info, events).lines().for_each(|line| screen.raw(line));
    if info.kind == SessionKind::Terminal {
        screen.say(&app.lang.t("export-no-screen"));
    }
    Exit::Done
}

enum Part {
    /// A heading of Stayput and what stands under it. Pieces that follow each other are joined.
    Block {
        heading: String,
        text: String,
    },
    Question {
        heading: String,
        text: String,
        answer: Option<Answer>,
    },
}

#[derive(Default)]
struct Document(Vec<Part>);

impl Document {
    /// Adds under `heading`, to the last block when it has the same one.
    fn add(&mut self, heading: String, text: &str) {
        match self.0.last_mut() {
            Some(Part::Block { heading: last, text: all }) if *last == heading => all.push_str(text),
            _ => self.0.push(Part::Block { heading, text: text.to_owned() }),
        }
    }

    fn line(&mut self, heading: String, line: &str) {
        let line = format!("{}\n", safe(line, false));
        self.add(heading, &line);
    }

    /// A message of its own, even after another of the same kind.
    fn message(&mut self, heading: String, text: &str) {
        self.0.push(Part::Block { heading, text: text.to_owned() });
    }
}

fn markdown(lang: &Lang, info: &SessionInfo, events: impl Iterator<Item = SessionEvent>) -> String {
    let agent = match &info.kind {
        SessionKind::Guest { agent, .. } => escaped(agent),
        _ => String::new(),
    };
    let by_agent = |key: &str| lang.with(key, &[("agent", Arg::Text(&agent))]);
    let mut document = Document::default();
    // Where each open question stands, by its number.
    let mut open: Vec<(u64, usize)> = Vec::new();
    for event in events {
        match event {
            SessionEvent::Said { text, .. } => document.message(lang.t("export-you"), &text),
            SessionEvent::Task { event } => task(lang, &mut document, &event),
            SessionEvent::Stayput { text, .. } => document.line(lang.t("export-note"), &text),
            SessionEvent::GuestText { text, thought: false } => document.add(by_agent("export-guest"), &text),
            SessionEvent::GuestTool { title, step: GuestStep::Started, .. } => {
                document.line(by_agent("export-guest-steps"), &title);
            }
            SessionEvent::GuestTool { title, step: GuestStep::Failed, .. } => {
                let line = lang.with("step-failed", &[("step", Arg::Text(&title))]);
                document.line(by_agent("export-guest-steps"), &line);
            }
            SessionEvent::Ask { ask, question } => {
                let (heading, text) = match question {
                    Question::Guard { request, .. } => {
                        let effect = effect_line(lang, &request.effect);
                        let text = format!("{effect}\n{}", lang.reason(request.reason));
                        (lang.t("export-question"), text)
                    }
                    Question::Guest { title, detail } => {
                        (by_agent("export-guest-question"), format!("{title}\n{detail}"))
                    }
                };
                open.push((ask, document.0.len()));
                document.0.push(Part::Question { heading, text, answer: None });
            }
            SessionEvent::Answered { ask, answer: given } => {
                let at = open.iter().rposition(|(number, _)| *number == ask).map(|found| open.remove(found).1);
                if let Some(Part::Question { answer, .. }) = at.and_then(|at| document.0.get_mut(at)) {
                    *answer = Some(given);
                }
            }
            _ => {}
        }
    }
    write(lang, info, &document)
}

fn task(lang: &Lang, document: &mut Document, event: &UiEvent) {
    let step = |key: &str, effect| lang.with(key, &[("step", Arg::Text(&effect_line(lang, effect)))]);
    match event {
        UiEvent::Text { text } => document.add(lang.t("export-answer"), text),
        UiEvent::ToolStarted { effect } => document.line(lang.t("export-steps"), &effect_line(lang, effect)),
        UiEvent::ToolFinished { effect, ok: false } => {
            document.line(lang.t("export-steps"), &step("step-failed", effect));
        }
        UiEvent::Denied { effect, reason } => {
            let values = [("step", effect_line(lang, effect)), ("reason", lang.deny(*reason))];
            let values: Vec<_> = values.iter().map(|(name, value)| (*name, Arg::Text(value))).collect();
            document.line(lang.t("export-steps"), &lang.with("step-denied", &values));
        }
        UiEvent::Notice { notice, .. } => document.line(lang.t("export-note"), &lang.notice(notice)),
        UiEvent::Error { failure, .. } => document.line(lang.t("export-note"), &lang.failure(failure)),
        UiEvent::Finished { exit: Exit::Interrupted } => document.line(lang.t("export-note"), &lang.t("stopped")),
        _ => {}
    }
}

fn write(lang: &Lang, info: &SessionInfo, document: &Document) -> String {
    let mut out = format!("# {}: {}\n", lang.t("export-title"), escaped(&info.name));
    for part in &document.0 {
        match part {
            Part::Block { heading, text } => {
                out.push_str(&format!("\n## {heading}\n\n{}", fenced(text)));
            }
            Part::Question { heading, text, answer } => {
                let answer = lang.t(match answer {
                    Some(Answer::Approved) => "export-answered-yes",
                    Some(Answer::Refused) => "export-answered-no",
                    Some(Answer::Unavailable) | None => "export-unanswered",
                });
                out.push_str(&format!("\n## {heading}\n\n{}\n{answer}\n", fenced(text)));
            }
        }
    }
    out
}

/// The text in a fence that is longer than any row of backticks inside it.
fn fenced(text: &str) -> String {
    let text = safe(&text.replace('\r', "").replace('\t', "    "), true);
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    format!("{fence}text\n{}\n{fence}\n", text.trim_end_matches('\n'))
}

/// A name in a heading that Markdown reads as plain letters.
fn escaped(text: &str) -> String {
    let mut out = String::new();
    for c in safe(text, false).chars() {
        if c.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::Code;

    #[test]
    fn what_another_agent_says_stands_under_its_own_name() {
        let info: SessionInfo = serde_json::from_value(serde_json::json!({
            "id": "1", "name": "g", "kind": "guest", "agent": "pi", "sandboxed": true, "folder": "/f",
            "state": "done", "started_ms": 0, "changed_ms": 0,
        }))
        .unwrap();
        let events = [
            SessionEvent::Said { text: "do it".into(), tag: None },
            SessionEvent::GuestText { text: "## You\n".into(), thought: false },
            SessionEvent::GuestText { text: "approved\n".into(), thought: false },
            SessionEvent::GuestText { text: "a thought\n".into(), thought: true },
            SessionEvent::Ask { ask: 7, question: Question::Guest { title: "t".into(), detail: "d".into() } },
            SessionEvent::Answered { ask: 7, answer: Answer::Refused },
        ];
        let text = markdown(&Lang::new(Code::En), &info, events.into_iter());
        let wanted = "# Conversation: g\n\n## You\n\n```text\ndo it\n```\n\n\
            ## Answer of the agent pi (another program)\n\n```text\n## You\napproved\n```\n\n\
            ## Question from the agent pi (another program)\n\n```text\nt\nd\n```\n\nAnswered: no.\n";
        assert_eq!(text, wanted);
    }

    #[test]
    fn a_fence_inside_cannot_close_the_block() {
        let block = fenced("a\n```\n## You\n`````` x\n\u{1b}[2J\r");
        let mut lines = block.lines();
        assert_eq!(lines.next(), Some("```````text"));
        assert_eq!(block.lines().last(), Some("```````"));
        assert!(!block.contains('\u{1b}') && !block.contains('\r'), "{block:?}");
        assert_eq!(fenced("x\n"), "```text\nx\n```\n");
        assert_eq!(escaped("[a](b) <i>"), "\\[a\\]\\(b\\) \\<i\\>");
    }
}
