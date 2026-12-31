//! The running terminal: PTY, threads, and the way the program ends.

use std::{
    io::{Read, Write},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use pahreba_contracts::{Exit, Session, SessionEvent, SessionState, session::Input};
use portable_pty::{Child, MasterPty, PtyPair, PtySize, native_pty_system};

use crate::{
    Shared, TerminalOptions, child,
    emulator::{Shown, clamp},
    lock,
    pace::{PIECE, Pace},
    processes::Family,
    resume::{Resume, token},
};

/// Longest wait of the main loop, so that a stop and an ended program are noticed.
const TICK: Duration = Duration::from_millis(20);
/// Output that may wait to be sent. Beyond it the program is not read and has to wait.
const PENDING: usize = 4 * PIECE;
/// Time a program has to end after the hangup.
const GRACE: Duration = Duration::from_secs(2);
/// Silence after the program's end that means all of its output has arrived.
const QUIET: Duration = Duration::from_millis(50);
/// Status and title change at most this often: each change is saved in the history.
const STATUS_INTERVAL: Duration = Duration::from_millis(100);

type Master = Arc<Mutex<Option<Box<dyn MasterPty + Send>>>>;

struct Pty {
    master: Master,
    output: Receiver<Vec<u8>>,
    input: SyncSender<Vec<u8>>,
    child: Box<dyn Child + Send + Sync>,
    /// Nobody will take the output any more: read it and throw it away.
    #[cfg_attr(not(unix), allow(dead_code, reason = "only Unix ends the processes from outside"))]
    abandon: Arc<AtomicBool>,
}

pub(crate) fn run(options: TerminalOptions, shared: Shared, session: Arc<dyn Session>) -> Exit {
    let (mut id, mut folder) = (String::new(), String::new());
    session.update(&mut |info| (id, folder) = (info.id.clone(), info.folder.clone()));
    if let Some(cwd) = &options.cwd {
        folder = cwd.to_string_lossy().into_owned();
    }
    let token = options.status_rules.resume.then(token).flatten();
    lock(&shared.state).emulator.replace_resume(Resume::new(token.clone(), folder.clone()));
    let pty = match start(&options, &folder, &id, token.as_deref()) {
        Ok(pty) => pty,
        Err(why) => {
            let message = format!("pahreba: cannot start the program: {}\r\n", crate::clean::clean(&why, 500));
            session.emit(SessionEvent::Output { data: STANDARD.encode(message) });
            return Exit::Error;
        }
    };
    Running::new(pty, shared, session).main_loop()
}

fn size(cols: u16, rows: u16) -> PtySize {
    let (cols, rows) = clamp(cols, rows);
    PtySize { rows, cols, pixel_width: 0, pixel_height: 0 }
}

fn start(options: &TerminalOptions, folder: &str, id: &str, token: Option<&str>) -> Result<Pty, String> {
    let why = |error: &dyn std::fmt::Display| error.to_string();
    // Opening a PTY is not safe to do from two threads at once on macOS (`ttyname` inside).
    static OPENING: Mutex<()> = Mutex::new(());
    let opening = lock(&OPENING);
    let pair = open(size(options.cols, options.rows)).map_err(|e| why(&e))?;
    let reader = pair.master.try_clone_reader().map_err(|e| why(&e))?;
    let writer = pair.master.take_writer().map_err(|e| why(&e))?;
    let child = pair.slave.spawn_command(child::command(options, folder, id, token)).map_err(|e| why(&e))?;
    // Our copy of the program's end would keep the output open after it has gone.
    drop(pair.slave);
    drop(opening);
    let abandon = Arc::<AtomicBool>::default();
    let output = read(reader, Arc::clone(&abandon));
    Ok(Pty { master: Arc::new(Mutex::new(Some(pair.master))), output, input: write(writer), child, abandon })
}

/// Opens a PTY, trying again: other programs opening one at the same moment can make it fail.
fn open(size: PtySize) -> Result<PtyPair, String> {
    let mut failed = String::new();
    for attempt in 0..5 {
        thread::sleep(Duration::from_millis(10 * attempt));
        match native_pty_system().openpty(size) {
            Ok(pair) => return Ok(pair),
            Err(error) => failed = error.to_string(),
        }
    }
    Err(failed)
}

fn read(mut reader: Box<dyn Read + Send>, abandon: Arc<AtomicBool>) -> Receiver<Vec<u8>> {
    let (sender, receiver) = sync_channel(32);
    thread::spawn(move || {
        let mut buffer = vec![0u8; 16 * 1024];
        loop {
            match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => {
                    if !deliver(&sender, buffer[..n].to_vec(), &abandon) {
                        break;
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
    });
    receiver
}

/// Waits for room, which holds the program back. False when there is no receiver.
fn deliver(sender: &SyncSender<Vec<u8>>, mut chunk: Vec<u8>, abandon: &AtomicBool) -> bool {
    loop {
        match sender.try_send(chunk) {
            Ok(()) => return true,
            Err(TrySendError::Disconnected(_)) => return false,
            Err(TrySendError::Full(back)) => chunk = back,
        }
        if abandon.load(Ordering::Acquire) {
            return true;
        }
        thread::sleep(Duration::from_millis(1));
    }
}

/// Writing has a thread of its own: a program that does not read must not stop anything else.
fn write(mut writer: Box<dyn Write + Send>) -> SyncSender<Vec<u8>> {
    let (sender, receiver) = sync_channel::<Vec<u8>>(64);
    thread::spawn(move || {
        for bytes in receiver {
            if writer.write_all(&bytes).and_then(|()| writer.flush()).is_err() {
                break;
            }
        }
    });
    sender
}

struct Running {
    pty: Pty,
    shared: Shared,
    session: Arc<dyn Session>,
    family: Family,
    pace: Pace,
    pending: Vec<u8>,
    /// A key was typed and nothing was sent since.
    echo: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
    closed: bool,
    heard: Instant,
    /// Nothing has arrived for a while although there was room for it.
    silent: bool,
    shown: Shown,
    shown_at: Instant,
}

impl Running {
    fn new(pty: Pty, shared: Shared, session: Arc<dyn Session>) -> Self {
        let now = Instant::now();
        let family = Family::new(pty.child.process_id().unwrap_or(0));
        let running = Self {
            pty,
            shared,
            session,
            family,
            pace: Pace::new(now),
            pending: Vec::new(),
            echo: Arc::default(),
            done: Arc::default(),
            closed: false,
            heard: now,
            silent: false,
            shown: Shown { state: SessionState::Idle, title: None, resume: None },
            shown_at: now - STATUS_INTERVAL,
        };
        running.session.emit(SessionEvent::State { state: SessionState::Idle });
        running.session.update(&mut |info| info.state = SessionState::Idle);
        running.forward_input();
        running.watch_for_stop();
        running
    }

    /// A stop is noticed by the main loop. Should that be stuck in a call to the session, this ends
    /// the processes without it.
    #[cfg(unix)]
    fn watch_for_stop(&self) {
        use crate::processes::Signal;

        let (session, done) = (Arc::clone(&self.session), Arc::clone(&self.done));
        let mut family = Family::new(self.pty.child.process_id().unwrap_or(0));
        let abandon = Arc::clone(&self.pty.abandon);
        thread::spawn(move || {
            while !done.load(Ordering::Acquire) {
                if session.stopping() {
                    thread::sleep(GRACE / 4);
                    if !done.load(Ordering::Acquire) {
                        // A process cannot finish exiting while its last output is not read.
                        abandon.store(true, Ordering::Release);
                        family.alive();
                        family.signal(&Signal::Hangup);
                        thread::sleep(GRACE);
                        if !done.load(Ordering::Acquire) {
                            family.alive();
                            family.signal(&Signal::Kill);
                        }
                    }
                    return;
                }
                thread::sleep(TICK);
            }
        });
    }

    #[cfg(not(unix))]
    fn watch_for_stop(&self) {}

    fn forward_input(&self) {
        let (session, shared) = (Arc::clone(&self.session), Arc::clone(&self.shared));
        let (master, input) = (Arc::clone(&self.pty.master), self.pty.input.clone());
        let (echo, done) = (Arc::clone(&self.echo), Arc::clone(&self.done));
        thread::spawn(move || {
            while !done.load(Ordering::Acquire) && !session.stopping() {
                match session.next(Duration::from_millis(50)) {
                    Some(Input::Type(bytes)) => {
                        lock(&shared.state).emulator.attended();
                        echo.store(true, Ordering::Release);
                        if input.send(bytes).is_err() {
                            break;
                        }
                    }
                    Some(Input::Resize { cols, rows }) => {
                        lock(&shared.state).emulator.resize(cols, rows);
                        if let Some(master) = lock(&master).as_ref() {
                            // A PTY that is closing cannot be resized, and needs not be.
                            let _ = master.resize(size(cols, rows));
                        }
                    }
                    // A terminal has keys, not messages.
                    Some(Input::Say { .. }) | None => {}
                }
            }
        });
    }

    fn main_loop(mut self) -> Exit {
        let mut ended: Option<(bool, Instant)> = None;
        while !self.session.stopping() {
            if ended.is_none()
                && let Ok(Some(status)) = self.pty.child.try_wait()
            {
                ended = Some((status.success(), Instant::now()));
            }
            if let Some((_, at)) = ended {
                let quiet = self.closed || self.silent;
                // Jobs left behind may write for ever.
                if (quiet && self.pending.is_empty()) || at.elapsed() >= GRACE {
                    break;
                }
            }
            self.publish(false);
            self.turn();
        }
        let success = ended.map(|(success, _)| success);
        self.end(success.is_some());
        match success {
            None => Exit::Interrupted,
            Some(true) => Exit::Done,
            Some(false) => Exit::Error,
        }
    }

    /// Sends one piece, or waits for more output.
    fn turn(&mut self) {
        let wait = if self.pending.is_empty() {
            TICK
        } else {
            self.pace.wait(self.pending.len(), self.echo.load(Ordering::Acquire), Instant::now())
        };
        if wait.is_zero() {
            self.send_piece();
        } else {
            self.receive(wait.min(TICK));
        }
    }

    fn receive(&mut self, wait: Duration) {
        if self.closed || self.pending.len() >= PENDING {
            thread::sleep(wait);
            return;
        }
        match self.pty.output.recv_timeout(wait) {
            Ok(chunk) => {
                self.pending.extend_from_slice(&chunk);
                while self.pending.len() < PENDING {
                    let Ok(more) = self.pty.output.try_recv() else { break };
                    self.pending.extend_from_slice(&more);
                }
                self.heard = Instant::now();
                self.silent = false;
            }
            Err(RecvTimeoutError::Timeout) => self.silent = self.heard.elapsed() >= QUIET,
            Err(RecvTimeoutError::Disconnected) => self.closed = true,
        }
    }

    fn send_piece(&mut self) {
        // The filter adds a few bytes here and there; they rarely need a second event.
        let length = self.pending.len().min(PIECE - 256);
        let piece = {
            let mut state = lock(&self.shared.state);
            let piece = state.emulator.filter(&self.pending[..length]);
            state.in_flight = true;
            piece
        };
        for bytes in piece.client.chunks(PIECE) {
            self.session.emit(SessionEvent::Output { data: STANDARD.encode(bytes) });
        }
        let sent = !piece.client.is_empty();
        let reply = {
            let mut state = lock(&self.shared.state);
            state.in_flight = false;
            state.emulator.apply(piece)
        };
        self.shared.landed.notify_all();
        self.pending.drain(..length);
        if sent {
            self.echo.store(false, Ordering::Release);
            self.pace.sent(Instant::now());
        }
        if !reply.is_empty() {
            // A program that asks and never reads gets no answer.
            let _ = self.pty.input.try_send(reply);
        }
    }

    /// Tells the session what changed in state, title and resume command.
    fn publish(&mut self, at_once: bool) {
        if !at_once && self.shown_at.elapsed() < STATUS_INTERVAL {
            return;
        }
        let next = lock(&self.shared.state).emulator.shown();
        if next == self.shown {
            return;
        }
        if next.state != self.shown.state {
            self.session.emit(SessionEvent::State { state: next.state });
        }
        if next.title != self.shown.title {
            self.session.emit(SessionEvent::Title { title: next.title.clone().unwrap_or_default() });
        }
        self.session.update(&mut |info| {
            info.state = next.state;
            info.title.clone_from(&next.title);
            info.resume.clone_from(&next.resume);
        });
        self.shown = next;
        self.shown_at = Instant::now();
    }

    /// Leaves no process behind and sends what is left.
    fn end(&mut self, by_itself: bool) {
        self.done.store(true, Ordering::Release);
        // Before anything else is said to the session: a stop must not depend on it.
        self.stop_processes();
        while !self.pending.is_empty() {
            self.send_piece();
        }
        self.publish(true);
        if by_itself {
            // What ended on its own has nothing to resume.
            self.session.update(&mut |info| info.resume = None);
        }
    }

    /// Reaps the program if it has ended and throws away output, without which it may not end.
    fn drain(&mut self) -> bool {
        while self.pty.output.try_recv().is_ok() {}
        matches!(self.pty.child.try_wait(), Ok(Some(_)) | Err(_))
    }

    #[cfg(unix)]
    fn stop_processes(&mut self) {
        use crate::processes::Signal;

        for signal in [Signal::Hangup, Signal::Kill] {
            let reaped = self.drain();
            if self.family.alive() == 0 && reaped {
                return;
            }
            self.family.signal(&signal);
            let until = Instant::now() + GRACE;
            while Instant::now() < until {
                let reaped = self.drain();
                if reaped && self.family.alive() == 0 {
                    return;
                }
                thread::sleep(Duration::from_millis(10));
            }
        }
    }

    #[cfg(windows)]
    fn stop_processes(&mut self) {
        // Closing the console is the hangup of Windows.
        lock(&self.pty.master).take();
        let until = Instant::now() + GRACE;
        while Instant::now() < until && !self.drain() {
            thread::sleep(Duration::from_millis(10));
        }
        self.family.kill_tree();
        let _ = self.pty.child.kill();
        let _ = self.pty.child.wait();
    }
}

impl Drop for Running {
    /// Also after a panic in the session: nothing outlives the terminal.
    fn drop(&mut self) {
        if !self.done.swap(true, Ordering::AcqRel) {
            self.stop_processes();
        }
        lock(&self.pty.master).take();
    }
}
