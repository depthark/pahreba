//! Showing a session in the terminal. Leaving it never stops the session.

use std::{
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

use vatra_contracts::{
    Answer, Approver, Exit, SessionEvent, SessionInfo, SessionKind, SessionState, UiEvent,
    session::{FromSession, GuestStep, Question, Refusal, ToSession, When},
};
use vatra_guard::StopFlag;
use vatra_host::{Sender, connect};

use crate::{
    App,
    approval::{Keyboard, TerminalApprover},
    lang::Arg,
    launch::sessions,
    safe::{safe, safe_json},
    terminal::{self, Tty},
};

const TICK: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Until {
    /// The agent has nothing more to do. Ctrl-C stops the work, as for a task without a session.
    Finished,
    /// The person leaves. Ctrl-C only leaves.
    Left,
}

struct Follower<'a> {
    app: &'a App,
    info: SessionInfo,
    sender: Sender,
    events: mpsc::Receiver<FromSession>,
    until: Until,
    /// How the last work ended.
    exit: Exit,
    /// Messages sent from here, which need not be shown again.
    sent: usize,
}

/// Shows a session. With `all` its whole history, else from the last message of the person.
pub fn follow(app: &App, info: SessionInfo, until: Until, all: bool) -> Exit {
    let connection = sessions(app).and_then(|folder| {
        connect(&folder, &info.id, None).map_err(|error| app.lang.about("session-failed", "text", &error.to_string()))
    });
    let mut connection = match connection {
        Ok(connection) => connection,
        Err(message) => {
            app.screen.lock().failure(&message);
            return Exit::Error;
        }
    };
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
    app.screen.lock().start_task(info.task.as_deref().unwrap_or(&info.id));
    let sent = usize::from(until == Until::Finished);
    Follower { app, info, sender, events, until, exit: Exit::Done, sent }.run(all)
}

impl Follower<'_> {
    fn run(mut self, all: bool) -> Exit {
        let mut state = self.info.state;
        let mut open = None;
        for message in self.history(all) {
            self.message(message, &mut state, &mut open);
        }
        loop {
            if let Some((ask, question)) = open.take()
                && !self.answer(ask, &question)
            {
                return self.leave();
            }
            if terminal::interrupted() {
                return self.leave();
            }
            if state == SessionState::Idle {
                if self.until == Until::Finished {
                    return self.exit;
                }
                match self.write() {
                    true => state = SessionState::Working,
                    false => return self.leave(),
                }
            }
            match self.events.recv_timeout(TICK) {
                Ok(message) => self.message(message, &mut state, &mut open),
                Err(mpsc::RecvTimeoutError::Timeout) => self.app.screen.lock().tick(Instant::now()),
                Err(mpsc::RecvTimeoutError::Disconnected) => return self.over(state),
            }
        }
    }

    /// What was saved before we came. An old question that was answered is not asked again.
    fn history(&self, all: bool) -> Vec<FromSession> {
        let mut past = Vec::new();
        while let Ok(message) = self.events.recv() {
            match message {
                FromSession::Current => break,
                message => past.push(message),
            }
        }
        let event = |message: &FromSession| match message {
            FromSession::Event { event, .. } => Some(event.clone()),
            _ => None,
        };
        let said = past.iter().rposition(|m| matches!(event(m).as_deref(), Some(SessionEvent::Said { .. })));
        if !all && let Some(said) = said.filter(|at| *at > 0) {
            past.drain(..said);
            self.say_plain("session-earlier");
        }
        past
    }

    fn message(&mut self, message: FromSession, state: &mut SessionState, open: &mut Option<(u64, Question)>) {
        if self.app.options.json
            && let Ok(line) = serde_json::to_string(&message)
        {
            self.app.screen.lock().raw(&safe_json(&line));
        }
        let event = match message {
            FromSession::Event { event, .. } => *event,
            FromSession::Refused { why: Refusal::NotOpen } => return self.say_plain("answered-elsewhere"),
            FromSession::Refused { why } => {
                let text = self.app.lang.about("session-failed", "text", &why.to_string());
                return self.app.screen.lock().failure(&text);
            }
            FromSession::Welcome { .. } | FromSession::Current => return,
        };
        match event {
            SessionEvent::State { state: new } => {
                *state = new;
                // A question of a process that died.
                if new != SessionState::Blocked {
                    *open = None;
                }
            }
            SessionEvent::Ask { ask, question } => *open = Some((ask, question)),
            SessionEvent::Answered { ask, .. } => {
                if open.as_ref().is_some_and(|(number, _)| *number == ask) {
                    *open = None;
                }
            }
            SessionEvent::Ended { exit } => self.exit = exit,
            _ if self.app.options.json => {}
            SessionEvent::Said { .. } if self.sent > 0 => self.sent -= 1,
            SessionEvent::Said { text } => {
                for line in text.lines() {
                    let line = self.app.lang.about("you-said", "text", line);
                    self.app.screen.lock().say(&line);
                }
            }
            SessionEvent::Task { event } => {
                if let UiEvent::Finished { exit } = event {
                    self.exit = exit;
                }
                self.app.screen.lock().show(&event);
            }
            SessionEvent::Vatra { text, error } => {
                let text = safe(&text, false);
                if error {
                    self.exit = Exit::Error;
                }
                let mut screen = self.app.screen.lock();
                if error { screen.failure(&text) } else { screen.say(&text) }
            }
            SessionEvent::GuestText { text, thought: false } => {
                self.app.screen.lock().show(&UiEvent::Text { text });
            }
            SessionEvent::GuestTool { title, step, .. } => {
                let title = safe(&title, false);
                let line = match step {
                    GuestStep::Started => title,
                    GuestStep::Failed => self.app.lang.with("step-failed", &[("step", Arg::Text(&title))]),
                    GuestStep::Done => return,
                };
                self.app.screen.lock().say(&line);
            }
            _ => {}
        }
    }

    /// Asks the person. `false` when they left without an answer: the question stays open.
    fn answer(&mut self, ask: u64, question: &Question) -> bool {
        if !terminal::can_ask() {
            self.say_plain("session-waits");
            self.exit = Exit::AwaitingApproval;
            return false;
        }
        let mut approver = TerminalApprover {
            screen: self.app.screen.clone(),
            lang: Arc::clone(&self.app.lang),
            keyboard: Some(Tty),
            stop: StopFlag::default(),
            saved: None,
            bell: !self.app.options.plain,
        };
        let answer = match question {
            Question::Guard { request, preview } => approver.ask(request, preview),
            Question::Guest { title, detail } => approver.ask_for_guest(title, detail),
        };
        if terminal::interrupted() || answer == Answer::Unavailable {
            return false;
        }
        self.send(&ToSession::Answer { ask, answer })
    }

    /// Takes the next message of the person. `false` when there is none.
    fn write(&mut self) -> bool {
        if !terminal::can_ask() {
            return false;
        }
        let mut keyboard = Tty;
        keyboard.discard();
        self.say_plain("ask-next");
        let Some(text) = keyboard.read_line().map(|line| line.trim().to_owned()).filter(|line| !line.is_empty()) else {
            return false;
        };
        self.sent += 1;
        self.send(&ToSession::Say { text, when: When::Now })
    }

    fn send(&self, message: &ToSession) -> bool {
        self.sender.send(message).is_ok()
    }

    fn leave(self) -> Exit {
        if self.until == Until::Finished && terminal::interrupted() {
            // Ctrl-C in front of a task means "stop", as it always did.
            self.send(&ToSession::Stop);
            let deadline = Instant::now() + Duration::from_secs(10);
            while let Ok(message) = self.events.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                if matches!(&message, FromSession::Event { event, .. } if matches!(**event, SessionEvent::Ended { .. }))
                {
                    break;
                }
            }
            self.app.screen.lock().stopped();
            return Exit::Interrupted;
        }
        if self.exit != Exit::AwaitingApproval || self.until == Until::Left {
            let line = self.app.lang.about("session-goes-on", "name", &self.info.name);
            self.app.screen.lock().say(&line);
        }
        if self.exit == Exit::AwaitingApproval { self.exit } else { Exit::Done }
    }

    /// The session closed the connection.
    fn over(self, state: SessionState) -> Exit {
        if self.until == Until::Left || state.is_live() {
            self.say_plain("session-over");
        }
        self.exit
    }

    fn say_plain(&self, key: &str) {
        let line = self.app.lang.t(key);
        self.app.screen.lock().say(&line);
    }
}

/// Can this kind be shown as lines?
pub fn as_lines(info: &SessionInfo) -> bool {
    info.kind != SessionKind::Terminal
}
