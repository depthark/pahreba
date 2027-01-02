//! `--wait`: for scripts. The answer goes to standard output, everything else to standard error, and
//! the exit code is the one of a task without a session. Nothing is ever asked here: a question ends
//! the waiting with exit code 2, and a person answers it with `stayput attach`.

use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde_json::json;
use stayput_contracts::{
    Exit, SessionEvent, SessionInfo, SessionState, UiEvent,
    session::{FromSession, GuestStep, ToSession, When},
};
use stayput_core::without_secrets;
use stayput_host::{Connection, Sender, connect};

use crate::{
    App,
    launch::sessions,
    safe::{safe, safe_json},
    sessions::{failed, guest_step, handle, said, stop_one},
    terminal,
};

const TICK: Duration = Duration::from_millis(100);

/// How our message is known when the session takes it.
enum Said {
    /// The first message of a session, as the session will repeat it.
    Words(String),
    Tag(String),
}

/// What is waited for.
struct Wanted {
    message: Said,
    /// The session was started for this message, so all of it is its answer, and it is ended after.
    own: bool,
    /// Ctrl-C stops the work, not only the waiting.
    stops: bool,
}

/// A new session: waits for the end of its task.
pub fn started(app: &App, info: &SessionInfo, text: &str) -> Exit {
    let wanted = Wanted { message: Said::Words(without_secrets(text)), own: true, stops: true };
    match open(app, info, None) {
        Ok(connection) => wait(app, info, connection, &wanted),
        Err(message) => failed(app, &message),
    }
}

/// A session that was over and goes on with the message; `before` events were saved by then.
pub fn woken(app: &App, info: &SessionInfo, text: &str, before: u64) -> Exit {
    let wanted = Wanted { message: Said::Words(without_secrets(text)), own: true, stops: false };
    match open(app, info, Some(before)) {
        Ok(connection) => wait(app, info, connection, &wanted),
        Err(message) => failed(app, &message),
    }
}

/// Sends the message to a session that runs and waits for the answer to it.
pub fn sent(app: &App, info: &SessionInfo, text: &str, when: When) -> Exit {
    let tag = tag();
    // Connected before sending, so that nothing is missed.
    let connection = open(app, info, Some(u64::MAX)).and_then(|mut connection| {
        // Until the session says it is current, what happens may not reach us yet.
        while !matches!(
            connection.recv().map_err(|error| said(app, &error.to_string()))?,
            Some(FromSession::Current) | None
        ) {}
        let message = ToSession::Say { text: text.to_owned(), when, tag: Some(tag.clone()) };
        connection.sender().send(&message).map_err(|error| said(app, &error.to_string()))?;
        Ok(connection)
    });
    let wanted = Wanted { message: Said::Tag(tag.clone()), own: false, stops: false };
    match connection {
        // Our message waits behind a question that is open.
        Ok(connection) if connection.info.state == SessionState::Blocked => {
            announce(app, info);
            decide(app, info)
        }
        Ok(connection) => wait(app, info, connection, &wanted),
        Err(message) => failed(app, &message),
    }
}

/// Differs from that of every other process of this computer, now and before.
fn tag() -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    format!("{}-{}", std::process::id(), now.as_nanos())
}

impl Said {
    fn is(&self, text: &str, tag: Option<&str>) -> bool {
        match self {
            Self::Words(words) => words == text,
            Self::Tag(ours) => tag == Some(ours),
        }
    }
}

fn open(app: &App, info: &SessionInfo, after: Option<u64>) -> Result<Connection, String> {
    let folder = sessions(app)?;
    connect(&folder, &info.id, after).map_err(|error| said(app, &error.to_string()))
}

/// The first line: which session this is, for the commands that follow.
fn announce(app: &App, info: &SessionInfo) {
    let mut screen = app.screen.lock();
    if app.options.json {
        let value = json!({ "type": "session", "id": info.id, "name": info.name, "folder": info.folder });
        screen.item(value, "");
    } else {
        screen.say(&app.lang.about("wait-session", "name", &info.name));
    }
}

fn decide(app: &App, info: &SessionInfo) -> Exit {
    let line = app.lang.about("wait-decision", "handle", &handle(info));
    app.screen.lock().say(&line);
    Exit::AwaitingApproval
}

fn wait(app: &App, info: &SessionInfo, mut connection: Connection, wanted: &Wanted) -> Exit {
    let sender = connection.sender();
    let (send, events) = mpsc::channel();
    // Reading blocks. The thread ends with this process or with the session.
    thread::spawn(move || {
        while let Ok(Some(message)) = connection.recv() {
            if send.send(message).is_err() {
                return;
            }
        }
    });
    terminal::reset_interrupt();
    announce(app, info);
    let mut waiting = Waiting { app, info, wanted, taken: false, shown: false, exit: Exit::Done };
    let exit = waiting.follow(&events, &sender);
    app.screen.lock().finish_text();
    // A script leaves no process behind; `say` wakes the session again.
    if wanted.own
        && !matches!(exit, Exit::AwaitingApproval | Exit::Interrupted)
        && let Ok(folder) = sessions(app)
    {
        // It may be over already.
        let _ = stop_one(&folder, info);
    }
    exit
}

struct Waiting<'a> {
    app: &'a App,
    info: &'a SessionInfo,
    wanted: &'a Wanted,
    /// The session has taken our message.
    taken: bool,
    /// The task has been named on the screen.
    shown: bool,
    /// How the work ended, as far as it has said.
    exit: Exit,
}

impl Waiting<'_> {
    fn follow(&mut self, events: &mpsc::Receiver<FromSession>, sender: &Sender) -> Exit {
        loop {
            if terminal::interrupted() {
                return self.interrupted(events, sender);
            }
            match events.recv_timeout(TICK) {
                Ok(FromSession::Event { event, .. }) => {
                    if let Some(exit) = self.event(*event) {
                        return exit;
                    }
                }
                Ok(FromSession::Refused { why }) => {
                    let text = self.app.lang.about("session-failed", "text", &why.to_string());
                    return failed(self.app, &text);
                }
                Ok(FromSession::Welcome { .. } | FromSession::Current) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => self.app.screen.lock().tick(Instant::now()),
                Err(mpsc::RecvTimeoutError::Disconnected) => return self.ended(Exit::Error),
            }
        }
    }

    /// `Some` when the waiting is over.
    fn event(&mut self, event: SessionEvent) -> Option<Exit> {
        match &event {
            SessionEvent::Said { text, tag } if self.wanted.message.is(text, tag.as_deref()) => self.taken = true,
            SessionEvent::Ask { .. } => return Some(decide(self.app, self.info)),
            SessionEvent::State { state: SessionState::Idle } if self.taken => return Some(self.exit),
            SessionEvent::Ended { exit } => return Some(self.ended(*exit)),
            // Before our message was taken, a running session talks about earlier work.
            _ if self.wanted.own || self.taken => self.show(event),
            _ => {}
        }
        None
    }

    fn show(&mut self, event: SessionEvent) {
        match event {
            SessionEvent::Task { event } => {
                if let UiEvent::Finished { exit } = event {
                    self.exit = exit;
                }
                self.name_task();
                self.app.screen.lock().show(&event);
            }
            SessionEvent::GuestText { text, thought: false } => {
                self.name_task();
                self.app.screen.lock().show(&UiEvent::Text { text });
            }
            SessionEvent::GuestTool { title, step: step @ (GuestStep::Started | GuestStep::Failed), .. } => {
                let line = guest_step(&self.app.lang, self.info, &title, step);
                self.app.screen.lock().say(&line);
            }
            SessionEvent::Stayput { text, error } => {
                let text = safe(&text, false);
                let mut screen = self.app.screen.lock();
                if error {
                    self.exit = Exit::Error;
                    screen.failure(&text);
                } else {
                    screen.say(&text);
                }
            }
            _ => {}
        }
    }

    /// The task has its number once it works; JSON lines carry it.
    fn name_task(&mut self) {
        if std::mem::replace(&mut self.shown, true) {
            return;
        }
        let found = sessions(self.app).ok().and_then(|folder| stayput_host::find(&folder, &self.info.id).ok());
        let task = found.and_then(|info| info.task).unwrap_or_else(|| self.info.id.clone());
        self.app.screen.lock().start_task(&safe_json(&task));
    }

    /// The session is over, or its connection is, before it said that the work is done. Only a clean
    /// end after our message was taken counts as done.
    fn ended(&self, exit: Exit) -> Exit {
        if self.exit != Exit::Done {
            return self.exit;
        }
        if self.taken && exit == Exit::Done {
            return Exit::Done;
        }
        let line = self.app.lang.t("wait-over");
        self.app.screen.lock().failure(&line);
        if exit == Exit::Done { Exit::Error } else { exit }
    }

    fn interrupted(&self, events: &mpsc::Receiver<FromSession>, sender: &Sender) -> Exit {
        if self.wanted.stops && sender.send(&ToSession::Stop).is_ok() {
            let deadline = Instant::now() + Duration::from_secs(10);
            while let Ok(message) = events.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                if matches!(&message, FromSession::Event { event, .. } if matches!(**event, SessionEvent::Ended { .. }))
                {
                    break;
                }
            }
        }
        let line = if self.wanted.stops {
            self.app.lang.t("stopped")
        } else {
            self.app.lang.about("session-goes-on", "name", &self.info.name)
        };
        self.app.screen.lock().say(&line);
        Exit::Interrupted
    }
}
