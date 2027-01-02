//! The commands for sessions: start, sessions, attach, say, end.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

use serde_json::json;
use stayput_contracts::{
    Exit, Failure, SessionEvent, SessionInfo, SessionKind, SessionState, UiEvent,
    gateway::Start,
    session::{FromSession, GuestStep, ToSession, When},
};

use crate::{
    App,
    args::ModelChoice,
    follow::{Until, follow},
    lang::{Arg, Lang},
    launch::{Order, launch, sessions},
    safe::safe,
    session_guest,
};

/// Sessions that are over and still listed.
const SHOWN: usize = 10;

pub fn failed(app: &App, message: &str) -> Exit {
    app.screen.lock().failure(message);
    Exit::Error
}

fn here() -> PathBuf {
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

pub fn task_order(app: &App, text: &str) -> Order {
    let model = app.options.model.as_ref().map(ModelChoice::to_string);
    let mut order = Order::new(app, Start::Task { text: text.to_owned(), model }, here());
    order.mcp.clone_from(&app.options.mcp);
    order
}

/// How a command names a session: by its name when that is safe to paste into a shell, else by its id.
pub fn handle(info: &SessionInfo) -> String {
    let plain = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ' ');
    let name = &info.name;
    if name.is_empty() || name.starts_with(['-', ' ']) || !name.chars().all(plain) {
        info.id.clone()
    } else if name.contains(' ') {
        format!("\"{name}\"")
    } else {
        name.clone()
    }
}

/// The session whose task works in `folder`, above it or below it. `own` is the one that asks.
fn holder(sessions: &Path, folder: &Path, own: Option<&str>) -> Option<SessionInfo> {
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let folder = real(folder);
    let mut held: Vec<_> = stayput_host::list(sessions).ok()?;
    held.retain(|info| {
        let other = real(Path::new(&info.folder));
        info.kind == SessionKind::Task
            && matches!(info.state, SessionState::Working | SessionState::Blocked)
            && own != Some(info.id.as_str())
            && (other.starts_with(&folder) || folder.starts_with(&other))
    });
    // The one that waits for the person is the one they can do something about.
    held.sort_by_key(|info| info.state != SessionState::Blocked);
    held.into_iter().next()
}

fn busy_text(lang: &Lang, info: &SessionInfo) -> String {
    let key = if info.state == SessionState::Blocked { "busy-waiting" } else { "busy-working" };
    let (name, handle) = (safe(&info.name, false), safe(&handle(info), false));
    lang.with(key, &[("name", Arg::Text(&name)), ("handle", Arg::Text(&handle))])
}

/// Lets the screen name the session that holds `folder`.
pub fn name_holder(app: &App, folder: PathBuf, own: Option<String>) {
    let (Ok(all), lang) = (sessions(app), Arc::clone(&app.lang)) else { return };
    let found = move || holder(&all, &folder, own.as_deref()).map(|info| busy_text(&lang, &info));
    app.screen.lock().set_holder(Box::new(found));
}

/// How long `start` waits to learn whether the folder is free.
const BEGINS: Duration = Duration::from_secs(10);

/// Whether the new session could not begin because another task works in the folder.
fn held_off(app: &App, info: &SessionInfo) -> bool {
    let Ok(folder) = sessions(app) else { return false };
    let Ok(mut connection) = stayput_host::connect(&folder, &info.id, None) else { return false };
    let (send, events) = mpsc::channel();
    // Reading blocks. The thread ends with this process or with the session.
    thread::spawn(move || {
        while let Ok(Some(message)) = connection.recv() {
            if send.send(message).is_err() {
                return;
            }
        }
    });
    let deadline = Instant::now() + BEGINS;
    while let Ok(message) = events.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        let FromSession::Event { event, .. } = message else { continue };
        match *event {
            SessionEvent::Task { event: UiEvent::Error { failure: Failure::FolderBusy, .. } } => return true,
            SessionEvent::Task { event: UiEvent::Started { .. } }
            | SessionEvent::Stayput { .. }
            | SessionEvent::Ended { .. } => break,
            _ => {}
        }
    }
    false
}

/// Takes back a session that never began, and says why.
fn never_began(app: &App, info: &SessionInfo) -> Exit {
    if let Ok(folder) = sessions(app) {
        // Nothing was done in it, so nothing is lost.
        let _ = stop_one(&folder, info).and_then(|()| stayput_host::remove(&folder, &info.id));
    }
    name_holder(app, PathBuf::from(&info.folder), Some(info.id.clone()));
    let message = app.screen.lock().busy();
    failed(app, &message)
}

/// A step of another agent. Its name stands first, so that no title reads as a line of Stayput.
pub fn guest_step(lang: &Lang, info: &SessionInfo, title: &str, step: GuestStep) -> String {
    let agent = if let SessionKind::Guest { agent, .. } = &info.kind { agent.as_str() } else { "?" };
    let key = if step == GuestStep::Failed { "guest-step-failed" } else { "guest-step" };
    let (agent, title) = (safe(agent, false), safe(title, false));
    lang.with(key, &[("agent", Arg::Text(&agent)), ("step", Arg::Text(&title))])
}

/// How `stayput start` does a task.
pub struct Task {
    pub mcp: Vec<String>,
    pub name: Option<String>,
    pub worktree: bool,
    pub wait: bool,
}

/// Starts work and leaves it alone.
pub fn start(app: &App, text: &str, task: Task) -> Exit {
    if text.trim().is_empty() {
        return app.usage("empty-task");
    }
    let mut order = task_order(app, text.trim());
    (order.name, order.worktree, order.mcp) = (task.name, task.worktree, task.mcp);
    match launch(app, order) {
        Ok(info) if held_off(app, &info) => never_began(app, &info),
        Ok(info) if task.wait => crate::wait::started(app, &info, text.trim()),
        Ok(info) => started(app, &info),
        Err(message) => failed(app, &message),
    }
}

fn started(app: &App, info: &SessionInfo) -> Exit {
    let value = json!({ "type": "session", "id": info.id, "name": info.name, "folder": info.folder });
    let mut lines = vec![app.lang.about("session-started", "name", &info.name)];
    if info.branch.is_some() {
        lines.push(app.lang.about("folder", "folder", &info.folder));
    }
    lines.push(app.lang.t("session-how-to"));
    app.screen.lock().item(value, &lines.join("\n"));
    Exit::Done
}

/// Everything that runs and the newest that are over; with `every` all of them.
pub fn list(app: &App, every: bool) -> Exit {
    let found =
        sessions(app).and_then(|folder| stayput_host::list(&folder).map_err(|error| said(app, &error.to_string())));
    let mut all = match found {
        Ok(all) => all,
        Err(message) => return failed(app, &message),
    };
    if all.is_empty() && !app.options.json {
        app.screen.lock().say(&app.lang.t("no-sessions"));
    }
    let over = all.iter().filter(|info| !info.state.is_live()).count();
    let mut hidden = if every || app.options.json { 0 } else { over.saturating_sub(SHOWN) };
    if hidden > 0 {
        app.screen.lock().say(&app.lang.with("older-sessions", &[("n", Arg::Number(hidden as u64))]));
    }
    // Oldest first, so that the newest stands next to the prompt.
    all.retain(|info| {
        let shown = info.state.is_live() || hidden == 0;
        hidden -= usize::from(!shown);
        shown
    });
    for info in &all {
        let mut value = serde_json::to_value(info).unwrap_or_default();
        value["type"] = "session".into();
        app.screen.lock().item(value, &line(app, info));
    }
    Exit::Done
}

/// One session in a list. What goes without saying is left out: Stayput's own kind, this folder.
fn line(app: &App, info: &SessionInfo) -> String {
    let lang = &app.lang;
    let name = safe(&info.name, false);
    // A session that the person cut short did not fail.
    let halted = info.state == SessionState::Done && info.exit == Some(Exit::Interrupted);
    let state = lang.t(if halted { "session-halted" } else { state_key(info.state) });
    let mut line = lang.with("session-line", &[("name", Arg::Text(&name)), ("state", Arg::Text(&state))]);
    match &info.kind {
        SessionKind::Task => {}
        SessionKind::Guest { agent, .. } => line = format!("{line}, {}", lang.about("kind-guest", "agent", agent)),
        SessionKind::Terminal => line = format!("{line}, {}", lang.t("kind-terminal")),
    }
    line.push('.');
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if real(Path::new(&info.folder)) != real(&here()) {
        line = format!("{line} {}", lang.about("session-folder", "folder", &info.folder));
    }
    line
}

fn state_key(state: SessionState) -> &'static str {
    match state {
        SessionState::Idle => "session-idle",
        SessionState::Working => "session-working",
        SessionState::Blocked => "session-blocked",
        SessionState::Done => "session-done",
        SessionState::Error => "session-error",
        SessionState::Lost => "session-lost",
    }
}

pub fn said(app: &App, detail: &str) -> String {
    app.lang.about("session-failed", "text", detail)
}

/// The named session, or the one a person most likely means: waiting first, then the newest live one.
pub fn find(app: &App, name: Option<&str>) -> Result<SessionInfo, String> {
    let folder = sessions(app)?;
    if let Some(name) = name {
        return stayput_host::find(&folder, name).map_err(|_| app.lang.about("session-unknown", "name", name));
    }
    let mut live: Vec<_> = stayput_host::list(&folder).map_err(|error| said(app, &error.to_string()))?;
    live.retain(|info| info.state.is_live());
    live.sort_by_key(|info| (info.state != SessionState::Blocked, std::cmp::Reverse(info.changed_ms)));
    live.into_iter().next().ok_or_else(|| app.lang.t("no-live-session"))
}

/// A session that waits for a decision, by the number of its task or the first one.
pub fn waiting(app: &App, task: Option<&str>) -> Option<SessionInfo> {
    let all = stayput_host::list(&sessions(app).ok()?).ok()?;
    let mut waiting = all.into_iter().filter(|info| info.state == SessionState::Blocked);
    waiting
        .find(|info| task.is_none_or(|task| info.task.as_deref() == Some(task) || info.id == task || info.name == task))
}

/// Shows a new session until its work is done, then lets it go. `stayput say` can wake it up.
pub fn to_the_end(app: &App, info: SessionInfo) -> Exit {
    let id = info.id.clone();
    let exit = follow(app, info, Until::Finished, true);
    if exit != Exit::AwaitingApproval
        && let Ok(folder) = sessions(app)
        && let Ok(connection) = stayput_host::connect(&folder, &id, Some(u64::MAX))
    {
        // It may be over already.
        let _ = connection.sender().send(&ToSession::Stop);
    }
    exit
}

pub fn attach(app: &App, name: Option<&str>, all: bool) -> Exit {
    let info = match find(app, name) {
        Ok(info) => info,
        Err(message) => return failed(app, &message),
    };
    others_wait(app, &info.id);
    crate::terminal::reset_interrupt();
    if info.kind == SessionKind::Terminal { show_terminal(app, &info) } else { follow(app, info, Until::Left, all) }
}

/// Only one session is shown: that others wait for a decision too would stay unseen.
fn others_wait(app: &App, shown: &str) {
    let Some(mut all) = sessions(app).ok().and_then(|folder| stayput_host::list(&folder).ok()) else { return };
    all.retain(|info| info.state == SessionState::Blocked && info.id != shown);
    if let Some(next) = all.first() {
        let handle = safe(&handle(next), false);
        let values = [("n", Arg::Number(all.len() as u64)), ("handle", Arg::Text(&handle))];
        app.screen.lock().say(&app.lang.with("others-wait", &values));
    }
}

fn show_terminal(app: &App, info: &SessionInfo) -> Exit {
    let connection = sessions(app).and_then(|folder| {
        stayput_host::connect(&folder, &info.id, None).map_err(|error| said(app, &error.to_string()))
    });
    match connection {
        Ok(connection) => crate::raw::follow(app, info, connection),
        Err(message) => failed(app, &message),
    }
}

pub struct Guest {
    pub agent: String,
    pub task: Option<String>,
    pub name: Option<String>,
    pub worktree: bool,
    pub hosts: Vec<String>,
    pub sandbox: bool,
}

/// Starts another agent and shows it.
pub fn guest(app: &App, guest: Guest) -> Exit {
    let ready = session_guest::entry(app, &guest.agent).and_then(|entry| {
        session_guest::installed(app, &entry, &here(), guest.sandbox)?;
        if guest.hosts.is_empty() { Ok(()) } else { session_guest::remember(app, entry, guest.hosts) }
    });
    if let Err(message) = ready {
        return failed(app, &message);
    }
    let mut order = Order::new(app, Start::Guest { agent: guest.agent, text: guest.task }, here());
    (order.name, order.worktree, order.sandbox) = (guest.name, guest.worktree, guest.sandbox);
    match launch(app, order) {
        Ok(info) if crate::terminal::can_ask() && !app.options.json => follow(app, info, Until::Left, true),
        Ok(info) => started(app, &info),
        Err(message) => failed(app, &message),
    }
}

/// Starts a shell in a session and shows it.
pub fn terminal(app: &App, name: Option<String>) -> Exit {
    // Asked before the shell exists: it would go on with nobody able to see it.
    if !crate::terminal::can_ask() || !crate::terminal::shows_output() {
        return failed(app, &app.lang.t("terminal-needs-terminal"));
    }
    let (cols, rows) = crate::terminal::size().unwrap_or((80, 24));
    let mut order = Order::new(app, Start::Terminal { cols, rows }, here());
    order.name = name;
    match launch(app, order) {
        Ok(info) => show_terminal(app, &info),
        Err(message) => failed(app, &message),
    }
}

/// Sends a message. An ended session of Stayput goes on in a new one with everything it knew.
pub fn say(app: &App, name: &str, text: &str, later: bool, wait: bool) -> Exit {
    if text.trim().is_empty() {
        return app.usage("empty-task");
    }
    let info = match find(app, Some(name)) {
        Ok(info) => info,
        Err(message) => return failed(app, &message),
    };
    let woke = !info.state.is_live();
    if wait && info.kind == SessionKind::Terminal {
        return failed(app, &app.lang.t("wait-no-terminal"));
    }
    let when = if later { When::Later } else { When::Now };
    if wait && !woke {
        return crate::wait::sent(app, &info, text.trim(), when);
    }
    // What was saved before the new message is not its answer.
    let before =
        sessions(app).ok().and_then(|folder| stayput_host::saved(&folder, &info.id).ok()).map_or(0, |s| s.len());
    let sent = if !woke {
        sessions(app).and_then(|folder| {
            stayput_host::connect(&folder, &info.id, Some(u64::MAX))
                .and_then(|connection| {
                    connection.sender().send(&ToSession::Say { text: text.trim().into(), when, tag: None })
                })
                .map_err(|error| said(app, &error.to_string()))
        })
    } else if info.kind == SessionKind::Task && info.task.is_some() {
        let what = task_order(app, text.trim()).what;
        launch(app, Order::again(app, what, info.clone())).map(drop)
    } else if let (SessionKind::Guest { agent, .. }, Some(_)) = (&info.kind, session_guest::conversation(&info)) {
        let what = Start::Guest { agent: agent.clone(), text: Some(text.trim().to_owned()) };
        launch(app, Order::again(app, what, info.clone())).map(drop)
    } else {
        Err(app.lang.about("session-ended", "name", &info.name))
    };
    match sent {
        Ok(()) if wait => crate::wait::woken(app, &info, text.trim(), before as u64),
        Ok(()) => {
            let key = if woke { "message-woke" } else { "message-sent" };
            app.screen.lock().say(&app.lang.about(key, "name", &info.name));
            Exit::Done
        }
        Err(message) => failed(app, &message),
    }
}

/// Stops the work of a session, or removes one that is over.
pub fn end(app: &App, name: &str, remove: bool) -> Exit {
    let info = match find(app, Some(name)) {
        Ok(info) => info,
        Err(message) => return failed(app, &message),
    };
    if !remove && !info.state.is_live() {
        app.screen.lock().say(&app.lang.about("session-ended", "name", &info.name));
        return Exit::Done;
    }
    let done = sessions(app).and_then(|folder| {
        let fail = |error: stayput_host::Error| said(app, &error.to_string());
        if info.state.is_live() {
            stop_one(&folder, &info).map_err(fail)?;
        }
        if remove { stayput_host::remove(&folder, &info.id).map_err(fail) } else { Ok(()) }
    });
    match done {
        Ok(()) => {
            let key = if remove { "session-removed" } else { "session-stopped" };
            let mut screen = app.screen.lock();
            screen.say(&app.lang.about(key, "name", &info.name));
            if let Some(branch) = info.branch.as_deref().filter(|_| remove) {
                let (folder, branch) = (safe(&info.folder, false), safe(branch, false));
                let values = [("folder", Arg::Text(&folder)), ("branch", Arg::Text(&branch))];
                screen.say(&app.lang.with("session-kept", &values));
            }
            Exit::Done
        }
        Err(message) => failed(app, &message),
    }
}

/// Asks a session to end and waits until it has.
pub fn stop_one(folder: &Path, info: &SessionInfo) -> Result<(), stayput_host::Error> {
    let connection = stayput_host::connect(folder, &info.id, Some(u64::MAX))?;
    connection.sender().send(&ToSession::Stop)?;
    for _ in 0..100 {
        if !stayput_host::find(folder, &info.id)?.state.is_live() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(stayput_host::Error::StillRunning)
}

/// Every live session, for `stayput stop`. Gives how many were stopped.
pub fn stop_all(app: &App) -> usize {
    let Some(folder) = sessions(app).ok().filter(|folder| folder.exists()) else { return 0 };
    let live = stayput_host::list(&folder).unwrap_or_default().into_iter().filter(|info| info.state.is_live());
    live.filter(|info| stop_one(&folder, info).is_ok()).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str) -> SessionInfo {
        serde_json::from_value(json!({
            "id": "0123456789", "name": name, "kind": "task", "folder": "/f",
            "state": "idle", "started_ms": 0, "changed_ms": 0,
        }))
        .unwrap()
    }

    #[test]
    fn a_command_never_carries_a_name_that_a_shell_would_read() {
        assert_eq!(handle(&named("fix")), "fix");
        assert_eq!(handle(&named("fix the tests 2")), "\"fix the tests 2\"");
        for name in ["$(rm x)", "a`b`", "a\"b", "a;b", "-rf", "a\nb", "a!b", ""] {
            assert_eq!(handle(&named(name)), "0123456789", "{name}");
        }
    }
}
