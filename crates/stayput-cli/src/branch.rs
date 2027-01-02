//! `stayput branch`: a new session with a copy of a conversation. Nothing is started: the copy is a
//! session that is over, and `stayput say` wakes it like any other.

use std::path::PathBuf;

use serde_json::json;
use stayput_contracts::{Exit, SessionEvent, SessionInfo, SessionKind};
use stayput_host::{Options, Saved, new_id};

use crate::{
    App,
    lang::Arg,
    launch::sessions,
    safe::safe,
    sessions::{failed, find, handle, said},
};

pub fn branch(app: &App, name: &str, back: usize, new: Option<String>) -> Exit {
    let found = find(app, Some(name)).and_then(|from| copy(app, &from, back, new).map(|made| (from, made)));
    match found {
        Ok((from, made)) => {
            let value = json!({ "type": "session", "id": made.id, "name": made.name, "folder": made.folder,
                "from": from.id });
            let lang = &app.lang;
            let (new, old) = (safe(&made.name, false), safe(&from.name, false));
            let values = [("name", Arg::Text(&new)), ("from", Arg::Text(&old))];
            let lines = [
                lang.with("branch-made", &values),
                lang.t("branch-files"),
                lang.about("branch-go-on", "handle", &handle(&made)),
            ];
            app.screen.lock().item(value, &lines.join("\n"));
            Exit::Done
        }
        Err(message) => failed(app, &message),
    }
}

fn copy(app: &App, from: &SessionInfo, back: usize, new: Option<String>) -> Result<SessionInfo, String> {
    let lang = &app.lang;
    match from.kind {
        SessionKind::Task => {}
        SessionKind::Guest { .. } => return Err(lang.t("branch-only-stayput")),
        SessionKind::Terminal => return Err(lang.t("branch-no-terminal")),
    }
    let nothing = || lang.about("branch-nothing", "name", &from.name);
    let task = from.task.as_deref().ok_or_else(nothing)?;
    let store = app.store()?;
    let store_error = |error| lang.store_error(&error);
    let messages = store.user_messages(task).map_err(store_error)?;
    if messages.is_empty() {
        return Err(nothing());
    }
    let keep = messages.len().checked_sub(back).filter(|keep| *keep > 0);
    let keep = keep.ok_or_else(|| lang.with("branch-too-far", &[("n", Arg::Number(messages.len() as u64))]))?;
    let folder: PathBuf = sessions(app)?;
    let failure = |error: stayput_host::Error| said(app, &error.to_string());
    let saved = stayput_host::saved(&folder, &from.id).map_err(failure)?;
    let end = cut(&saved, &messages, keep).ok_or_else(|| lang.t("branch-unclear"))?;
    let id = new_id();
    let options = Options {
        sessions: folder,
        id,
        name: new.unwrap_or_else(|| from.name.clone()),
        kind: SessionKind::Task,
        folder: from.folder.clone(),
        branch: from.branch.clone(),
        model: from.model.clone(),
        task: Some(store.branch_task(task, keep).map_err(store_error)?),
        resume: from.resume.clone(),
    };
    stayput_host::create_over(&options, history(app, from, saved, end)).map_err(failure)
}

/// How many saved events come before the message number `keep` of the journal. The journal and the
/// history are written apart: each message is looked for after the one before it. A message that
/// stands for a file, as `/review` does, is written differently in the two.
fn cut(saved: &[Saved], messages: &[String], keep: usize) -> Option<usize> {
    if keep == messages.len() {
        return Some(saved.len());
    }
    let mut from = 0;
    let mut at = 0;
    for message in messages.iter().take(keep + 1) {
        let found = saved.iter().skip(from).position(
            |saved| matches!(&saved.event, SessionEvent::Said { text, .. } if text == message || text.starts_with('/')),
        )?;
        at = from + found;
        from = at + 1;
    }
    Some(at)
}

/// What the new session shows as its past: what was said and done, without the questions and their
/// answers, so that nothing in it reads as approved here.
fn history(app: &App, from: &SessionInfo, saved: Vec<Saved>, end: usize) -> Vec<(u64, SessionEvent)> {
    let kept = |event: &SessionEvent| {
        matches!(event, SessionEvent::Said { .. } | SessionEvent::Task { .. } | SessionEvent::Stayput { .. })
    };
    let mut history: Vec<_> =
        saved.into_iter().take(end).filter(|saved| kept(&saved.event)).map(|s| (s.at_ms, s.event)).collect();
    let now = history.last().map_or(0, |(at, _)| *at);
    let old = safe(&from.name, false);
    let note = app.lang.with("branch-copy-of", &[("from", Arg::Text(&old))]);
    history.push((now, SessionEvent::Stayput { text: note, error: false }));
    history.push((now, SessionEvent::Stayput { text: app.lang.t("branch-files"), error: false }));
    history.push((now, SessionEvent::Ended { exit: Exit::Done }));
    history
}
