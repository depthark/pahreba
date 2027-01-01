//! `pahreba search`: lines of the saved histories. It only reads files, so it never starts or wakes a
//! session.

use pahreba_contracts::{Exit, SessionEvent, SessionInfo, SessionKind, UiEvent};
use serde_json::json;

use crate::{
    App,
    lang::{Arg, Lang},
    launch::sessions,
    render::effect_line,
    safe::safe,
    sessions::{failed, find, said},
};

/// Hits that are printed. The rest are only counted.
const MOST: usize = 50;
/// Characters of a line before and after the start of the hit.
const BEFORE: usize = 40;
const SHOWN: usize = 110;

/// Who said a line.
#[derive(Clone, Copy)]
enum Who<'a> {
    You,
    Pahreba,
    Guest(&'a str),
}

pub fn search(app: &App, text: &str, name: Option<&str>) -> Exit {
    let wanted = fold(text.trim()).0;
    if wanted.is_empty() {
        return app.usage("usage-other");
    }
    let found = match name {
        Some(name) => find(app, Some(name)).map(|info| vec![info]),
        None => {
            sessions(app).and_then(|folder| pahreba_host::list(&folder).map_err(|error| said(app, &error.to_string())))
        }
    };
    let (mut all, folder) = match found.and_then(|all| Ok((all, sessions(app)?))) {
        Ok(found) => found,
        Err(message) => return failed(app, &message),
    };
    all.sort_by_key(|info| std::cmp::Reverse(info.started_ms));
    let mut hits = 0_u64;
    for info in &all {
        // One that cannot be read, or was removed meanwhile, does not hide the others.
        let Ok(history) = pahreba_host::saved(&folder, &info.id) else { continue };
        for saved in history {
            if let Some((who, lines)) = words(&app.lang, info, &saved.event) {
                for line in lines.lines() {
                    let Some(at) = position(line, &wanted) else { continue };
                    hits += 1;
                    if hits <= MOST as u64 {
                        show(app, info, who, &excerpt(line, at));
                    }
                }
            }
        }
    }
    let more = hits.saturating_sub(MOST as u64);
    let mut screen = app.screen.lock();
    if more > 0 {
        let text = app.lang.with("search-more", &[("n", Arg::Number(more))]);
        if app.options.json {
            screen.item(json!({ "type": "more", "n": more }), &text);
        } else {
            screen.say(&text);
        }
    }
    if hits == 0 && !app.options.json {
        screen.say(&app.lang.t("search-none"));
    }
    Exit::Done
}

/// The text of an event that a person or a program has said, with whose it is.
fn words<'a>(lang: &Lang, info: &'a SessionInfo, event: &SessionEvent) -> Option<(Who<'a>, String)> {
    let guest = match &info.kind {
        SessionKind::Guest { agent, .. } => agent.as_str(),
        _ => "",
    };
    Some(match event {
        SessionEvent::Said { text, .. } => (Who::You, text.clone()),
        SessionEvent::Task { event: UiEvent::Text { text } } => (Who::Pahreba, text.clone()),
        SessionEvent::Task { event: UiEvent::ToolStarted { effect } } => (Who::Pahreba, effect_line(lang, effect)),
        SessionEvent::Pahreba { text, .. } => (Who::Pahreba, text.clone()),
        SessionEvent::GuestText { text, thought: false } => (Who::Guest(guest), text.clone()),
        SessionEvent::GuestTool { title, .. } => (Who::Guest(guest), title.clone()),
        _ => return None,
    })
}

fn show(app: &App, info: &SessionInfo, who: Who<'_>, line: &str) {
    let lang = &app.lang;
    let (kind, who) = match who {
        Who::You => ("you", lang.t("who-you")),
        Who::Pahreba => ("pahreba", lang.t("who-pahreba")),
        Who::Guest(agent) => ("guest", lang.about("who-guest", "agent", agent)),
    };
    let value = json!({ "type": "hit", "session": info.id, "name": info.name, "who": kind, "text": line });
    let (name, line) = (safe(&info.name, false), safe(line, false));
    let values = [("name", Arg::Text(&name)), ("who", Arg::Text(&who)), ("text", Arg::Text(&line))];
    app.screen.lock().item(value, &lang.with("search-hit", &values));
}

/// A letter as it is compared: small and without its marks, as far as the Latin letters of the
/// languages around here go.
fn plain(c: char) -> char {
    let c = c.to_lowercase().next().unwrap_or(c);
    let marked = [
        ('a', "áäàâãåą"),
        ('c', "čćç"),
        ('d', "ďđ"),
        ('e', "éěèêëę"),
        ('i', "íìîï"),
        ('l', "ĺľł"),
        ('n', "ňńñ"),
        ('o', "óôöòõőø"),
        ('r', "ŕř"),
        ('s', "šśş"),
        ('t', "ťţ"),
        ('u', "úůüùûű"),
        ('y', "ýÿ"),
        ('z', "žźż"),
    ];
    marked.iter().find(|(_, forms)| forms.contains(c)).map_or(c, |(base, _)| *base)
}

/// The comparable form, and for each of its letters the number of the letter it came from.
fn fold(text: &str) -> (Vec<char>, Vec<usize>) {
    text.chars()
        .enumerate()
        // Marks that are written after their letter.
        .filter(|(_, c)| !('\u{300}'..='\u{36f}').contains(c))
        .map(|(index, c)| (plain(c), index))
        .unzip()
}

/// The number of the letter of `line` where `wanted` begins.
fn position(line: &str, wanted: &[char]) -> Option<usize> {
    let (letters, from) = fold(line);
    let at = letters.windows(wanted.len()).position(|window| window == wanted)?;
    from.get(at).copied()
}

/// The part of a long line around the hit.
fn excerpt(line: &str, at: usize) -> String {
    let start = at.saturating_sub(BEFORE);
    let part: String = line.chars().skip(start).take(SHOWN).map(|c| if c == '\t' { ' ' } else { c }).collect();
    let before = if start > 0 { "..." } else { "" };
    let after = if line.chars().count() > start + SHOWN { "..." } else { "" };
    format!("{before}{}{after}", part.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_and_marks_do_not_matter() {
        let wanted = fold("Zltoucky KUN").0;
        assert_eq!(position("Príliš žľtoučký kůň", &wanted), Some(7));
        assert_eq!(position("z\u{30c}ltoucky kun", &wanted), Some(0));
        assert_eq!(position("something else", &wanted), None);
    }

    #[test]
    fn a_long_line_is_cut_around_the_hit() {
        let line = format!("{}needle{}", "é".repeat(200), "x".repeat(200));
        let cut = excerpt(&line, 200);
        assert!(cut.starts_with("...é") && cut.contains("needle") && cut.ends_with("x..."), "{cut}");
        assert_eq!(cut.chars().count(), SHOWN + 6);
        assert_eq!(excerpt("short", 0), "short");
    }
}
