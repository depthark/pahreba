//! The state of a session process: what the body does goes to the history and to the clients, what
//! clients say goes to the body.

use std::{
    collections::VecDeque,
    fs::File,
    io::{self, Write},
    path::PathBuf,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use pahreba_contracts::{
    Answer, Exit, Failure, Session, SessionEvent, SessionInfo, SessionState, UiEvent,
    session::{FromSession, Input, Question, Refusal},
};

use crate::{
    history::Tail,
    outbox::Outbox,
    store::{self, clean},
};

/// Small pieces of text that come within this time become one event.
const MERGE: Duration = Duration::from_millis(50);
const MERGE_BYTES: usize = 32 * 1024;
const MAX_INPUTS: usize = 256;
const MAX_INPUT_BYTES: usize = 4 * 1024 * 1024;
const TITLE_CHARS: usize = 200;

struct Pending {
    event: SessionEvent,
    since: Instant,
}

struct State {
    info: SessionInfo,
    dir: PathBuf,
    log: File,
    seq: u64,
    clients: Vec<Arc<Outbox>>,
    inputs: VecDeque<(Input, usize)>,
    input_bytes: usize,
    /// The open question and, once somebody was first, its answer.
    open: Option<(u64, Option<Answer>)>,
    pending: Option<Pending>,
    stopping: bool,
    /// A client asked to stop while there was work or an open question.
    cut_short: bool,
    /// The history could not be written; nothing more happens.
    broken: bool,
    /// Why nothing can be saved any more, for clients that come after it happened.
    failure: Option<String>,
    ended: bool,
}

pub struct Hub {
    state: Mutex<State>,
    /// Inputs, answers, stopping.
    changed: Condvar,
    /// Pending text or the end.
    merging: Condvar,
    /// One question at a time.
    asking: Mutex<()>,
    pub folder: PathBuf,
    pub dir: PathBuf,
    screen: Option<Box<dyn Fn() -> SessionEvent + Send + Sync>>,
}

fn line(seq: Option<u64>, event: SessionEvent) -> serde_json::Result<String> {
    let message = FromSession::Event { seq, at_ms: store::now_ms(), event: Box::new(event) };
    Ok(serde_json::to_string(&message)? + "\n")
}

/// Text that can be added to text of the same sort.
fn merged(into: &mut SessionEvent, more: &SessionEvent) -> bool {
    use SessionEvent::{GuestText, Task};
    match (into, more) {
        (Task { event: UiEvent::Text { text } }, Task { event: UiEvent::Text { text: more } }) => text.push_str(more),
        (GuestText { text, thought }, GuestText { text: more, thought: same }) if thought == same => {
            text.push_str(more);
        }
        _ => return false,
    }
    true
}

fn text_len(event: &SessionEvent) -> Option<usize> {
    match event {
        SessionEvent::Task { event: UiEvent::Text { text } } | SessionEvent::GuestText { text, .. } => Some(text.len()),
        _ => None,
    }
}

impl State {
    fn send(&mut self, line: &Arc<str>) {
        self.clients.retain(|client| client.push(line.clone()));
    }

    /// For events that are not saved.
    fn send_live(&mut self, event: SessionEvent) {
        if let Ok(line) = line(None, event) {
            self.send(&line.into());
        }
    }

    /// Saves and sends. `false` when there is no record, so the caller must not act on it.
    fn record(&mut self, event: SessionEvent) -> bool {
        if self.broken {
            return false;
        }
        let durable =
            matches!(event, SessionEvent::Ask { .. } | SessionEvent::Answered { .. } | SessionEvent::Ended { .. });
        let written = line(Some(self.seq + 1), event).map_err(io::Error::from).and_then(|line| {
            self.log.write_all(line.as_bytes())?;
            if durable {
                self.log.sync_data()?;
            }
            Ok(line)
        });
        match written {
            Ok(line) => {
                self.seq += 1;
                self.info.changed_ms = store::now_ms();
                self.send(&line.into());
                true
            }
            Err(error) => {
                self.fail(&error);
                false
            }
        }
    }

    /// Work without a record is not done: the session stops.
    fn fail(&mut self, error: &io::Error) {
        if self.broken {
            return;
        }
        self.broken = true;
        self.stopping = true;
        self.info.state = SessionState::Error;
        self.info.exit = Some(Exit::Error);
        // Best effort: without it the session shows as lost, which is true enough.
        drop(store::write_info(&self.dir, &self.info));
        let detail = format!("the history of the session cannot be written, so the work was stopped: {error}");
        drop(writeln!(io::stderr(), "pahreba: {detail}"));
        self.failure = Some(detail.clone());
        self.send_live(SessionEvent::Task { event: Failure::Other { detail }.into() });
        self.send_live(SessionEvent::State { state: SessionState::Error });
    }

    fn save_info(&mut self) {
        if let Err(error) = store::write_info(&self.dir, &self.info) {
            self.fail(&error);
        }
    }

    fn flush(&mut self) {
        if let Some(pending) = self.pending.take() {
            self.record(pending.event);
        }
    }

    fn set_state(&mut self, state: SessionState) {
        if self.broken || self.info.state == state {
            return;
        }
        self.flush();
        self.info.state = state;
        self.info.changed_ms = store::now_ms();
        self.save_info();
        self.record(SessionEvent::State { state });
    }
}

impl Hub {
    pub fn new(
        folder: PathBuf,
        dir: PathBuf,
        info: SessionInfo,
        log: File,
        tail: Tail,
        screen: Option<Box<dyn Fn() -> SessionEvent + Send + Sync>>,
    ) -> Arc<Self> {
        let state = State {
            info,
            dir: dir.clone(),
            log,
            seq: tail.seq,
            clients: Vec::new(),
            inputs: VecDeque::new(),
            input_bytes: 0,
            open: None,
            pending: None,
            stopping: false,
            cut_short: false,
            broken: false,
            failure: None,
            ended: false,
        };
        let hub = Arc::new(Self {
            state: Mutex::new(state),
            changed: Condvar::new(),
            merging: Condvar::new(),
            asking: Mutex::new(()),
            folder,
            dir,
            screen,
        });
        let mut state = hub.lock();
        if let Some(ask) = tail.open {
            state.record(SessionEvent::Answered { ask, answer: Answer::Unavailable });
        }
        state.record(SessionEvent::State { state: SessionState::Working });
        drop(state);
        hub
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait<'a>(&self, state: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        self.changed.wait(state).unwrap_or_else(PoisonError::into_inner)
    }

    pub fn info(&self) -> SessionInfo {
        self.lock().info.clone()
    }

    /// Writes merged text when its time is up. Runs on its own thread until the end.
    pub fn merge_loop(&self) {
        let mut state = self.lock();
        while !state.ended {
            let due = state.pending.as_ref().map(|p| MERGE.saturating_sub(p.since.elapsed()));
            state = match due {
                None => self.merging.wait(state).unwrap_or_else(PoisonError::into_inner),
                Some(Duration::ZERO) => {
                    state.flush();
                    state
                }
                Some(rest) => self.merging.wait_timeout(state, rest).unwrap_or_else(PoisonError::into_inner).0,
            };
        }
    }

    /// Adds a client at a point where nothing is missing and nothing comes twice. Returns the number
    /// of the last saved event before what its outbox will get, or `None` to ask again after the
    /// caller has sent the history up to the returned number.
    pub fn join(&self, client: &Arc<Outbox>, sent: u64) -> (u64, bool) {
        let mut state = self.lock();
        state.flush();
        let upto = state.seq;
        // Far behind: read the file first, so that the queue does not fill up meanwhile.
        if upto.saturating_sub(sent) > 64 && !state.ended {
            return (upto, false);
        }
        if let Some(screen) = &self.screen
            && let Ok(line) = line(None, screen())
        {
            client.push(line.into());
        }
        if let Some(detail) = state.failure.clone()
            && let Ok(line) = line(None, SessionEvent::Task { event: Failure::Other { detail }.into() })
        {
            client.push(line.into());
        }
        if state.ended {
            client.finish();
        } else {
            state.clients.push(client.clone());
        }
        (upto, true)
    }

    pub fn last_seq(&self) -> u64 {
        self.lock().seq
    }

    pub fn leave(&self, client: &Arc<Outbox>) {
        self.lock().clients.retain(|other| !Arc::ptr_eq(other, client));
        client.close();
    }

    /// Waits for room: a client that types faster than the body reads is held back.
    pub fn push_input(&self, input: Input, bytes: usize) {
        let mut state = self.lock();
        while !state.stopping
            && !state.ended
            && (state.inputs.len() >= MAX_INPUTS
                || (state.input_bytes + bytes > MAX_INPUT_BYTES && !state.inputs.is_empty()))
        {
            state = self.wait(state);
        }
        if state.stopping || state.ended {
            return;
        }
        state.input_bytes += bytes;
        state.inputs.push_back((input, bytes));
        self.changed.notify_all();
    }

    /// The first answer to the open question wins.
    pub fn answer(&self, ask: u64, answer: Answer) -> Result<(), Refusal> {
        if answer == Answer::Unavailable {
            return Err(Refusal::BadMessage);
        }
        let mut state = self.lock();
        if state.stopping || state.open != Some((ask, None)) {
            return Err(Refusal::NotOpen);
        }
        state.flush();
        if !state.record(SessionEvent::Answered { ask, answer }) {
            return Err(Refusal::NotOpen);
        }
        state.open = Some((ask, Some(answer)));
        self.changed.notify_all();
        Ok(())
    }

    /// `name` is already clean and unique; the caller holds the names lock.
    pub fn rename(&self, name: String) {
        let mut state = self.lock();
        if state.ended || state.broken {
            return;
        }
        state.flush();
        state.info.name = name.clone();
        state.save_info();
        state.record(SessionEvent::Renamed { name });
    }

    pub fn stop(&self) {
        let mut state = self.lock();
        state.cut_short |= matches!(state.info.state, SessionState::Working | SessionState::Blocked);
        state.stopping = true;
        drop(state);
        self.changed.notify_all();
    }

    /// The body returned: say how it went and let the clients go.
    pub fn finish(&self, exit: Exit) -> Exit {
        let mut state = self.lock();
        state.flush();
        // Work that the person cut short did not fail, however its last step ended.
        let exit = if state.cut_short && exit != Exit::Done { Exit::Interrupted } else { exit };
        if !state.broken {
            let fine = exit == Exit::Done || (state.stopping && exit == Exit::Interrupted);
            let end = if fine { SessionState::Done } else { SessionState::Error };
            state.info.state = end;
            state.info.exit = Some(exit);
            state.info.changed_ms = store::now_ms();
            // The file first: a client that sees the end and looks at the list finds it there.
            state.save_info();
            state.record(SessionEvent::State { state: end });
            state.record(SessionEvent::Ended { exit });
        }
        state.ended = true;
        state.stopping = true;
        state.open = None;
        for client in state.clients.drain(..) {
            client.finish();
        }
        self.changed.notify_all();
        self.merging.notify_all();
        if state.broken { Exit::Error } else { exit }
    }
}

impl Session for Hub {
    fn emit(&self, event: SessionEvent) {
        let mut state = self.lock();
        if state.ended || state.broken {
            return;
        }
        if let Some(length) = text_len(&event) {
            if let Some(pending) = &mut state.pending
                && merged(&mut pending.event, &event)
            {
                if text_len(&pending.event).is_some_and(|n| n >= MERGE_BYTES) {
                    state.flush();
                }
                return;
            }
            state.flush();
            if length >= MERGE_BYTES {
                state.record(event);
            } else {
                state.pending = Some(Pending { event, since: Instant::now() });
                self.merging.notify_all();
            }
            return;
        }
        match event {
            // These are the host's own words; a body cannot put them into the record.
            SessionEvent::Ask { .. }
            | SessionEvent::Answered { .. }
            | SessionEvent::Renamed { .. }
            | SessionEvent::Ended { .. } => {}
            SessionEvent::Output { .. } | SessionEvent::Screen { .. } => {
                state.flush();
                state.send_live(event);
            }
            SessionEvent::State { state: new } => state.set_state(new),
            SessionEvent::Title { title } => {
                state.flush();
                let title = clean(&title, TITLE_CHARS);
                state.info.title = Some(title.clone());
                state.save_info();
                state.record(SessionEvent::Title { title });
            }
            other => {
                state.flush();
                state.record(other);
            }
        }
    }

    fn ask(&self, question: Question) -> Answer {
        let _one = self.asking.lock().unwrap_or_else(PoisonError::into_inner);
        let mut state = self.lock();
        state.flush();
        if state.stopping {
            return Answer::Unavailable;
        }
        // Not to be guessed, so that nobody can answer what has not been shown. Below 2^53 for
        // clients written in JavaScript.
        let ask = (store::random() >> 12).max(1);
        let before = state.info.state;
        state.open = Some((ask, None));
        state.set_state(SessionState::Blocked);
        if !state.record(SessionEvent::Ask { ask, question }) {
            return Answer::Unavailable;
        }
        while !state.stopping && state.open == Some((ask, None)) {
            state = self.wait(state);
        }
        let given = state.open.take().and_then(|(_, answer)| answer);
        if given.is_none() {
            state.record(SessionEvent::Answered { ask, answer: Answer::Unavailable });
        }
        state.set_state(before);
        match given {
            // A stop that came after the answer still wins: nothing new is done then.
            Some(answer) if !state.stopping => answer,
            _ => Answer::Unavailable,
        }
    }

    fn next(&self, wait: Duration) -> Option<Input> {
        let deadline = Instant::now().checked_add(wait);
        let mut state = self.lock();
        loop {
            if state.stopping {
                return None;
            }
            if let Some((input, bytes)) = state.inputs.pop_front() {
                state.input_bytes -= bytes;
                self.changed.notify_all();
                return Some(input);
            }
            state = match deadline {
                None => self.wait(state),
                Some(deadline) => {
                    let rest = deadline.saturating_duration_since(Instant::now());
                    if rest.is_zero() {
                        return None;
                    }
                    self.changed.wait_timeout(state, rest).unwrap_or_else(PoisonError::into_inner).0
                }
            };
        }
    }

    fn stopping(&self) -> bool {
        self.lock().stopping
    }

    fn update(&self, change: &mut dyn FnMut(&mut SessionInfo)) {
        let mut state = self.lock();
        if state.ended || state.broken {
            return;
        }
        let old = state.info.clone();
        let mut new = old.clone();
        change(&mut new);
        let wanted = new.state;
        // What identifies a session and how it ended is not the body's to change.
        new.id = old.id;
        new.name = old.name;
        new.kind = old.kind;
        new.started_ms = old.started_ms;
        new.exit = old.exit;
        new.state = old.state;
        new.title = new.title.map(|t| clean(&t, TITLE_CHARS));
        new.changed_ms = store::now_ms();
        let title = (new.title != old.title).then(|| new.title.clone()).flatten();
        state.info = new;
        state.flush();
        state.save_info();
        if let Some(title) = title {
            state.record(SessionEvent::Title { title });
        }
        state.set_state(wanted);
    }
}
