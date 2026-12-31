//! Real terminals and what is on their screen.
//!
//! [`Terminal`] is a `Body`: it runs a program on a PTY inside a session process. Everything the
//! program writes is foreign and possibly hostile: it is filtered before our emulator or a client
//! sees it, and no sequence in it can ask a question, approve anything or run anything.

mod blocks;
mod child;
mod clean;
mod emulator;
mod pace;
mod processes;
mod replay;
mod resume;
mod run;
mod scan;
mod status;
mod text;
mod vt;

#[cfg(test)]
mod emulator_tests;

use std::{
    path::PathBuf,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use pahreba_contracts::{Body, Exit, Session, SessionEvent};

pub use blocks::CommandBlock;
pub use replay::with_line;
pub use text::TextRange;

use emulator::Emulator;

/// Which signals of a program change what lists show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatusRules {
    /// OSC 7501.
    pub program_status: bool,
    /// OSC 0 and 2.
    pub titles: bool,
    /// OSC 7577: a resume command is stored as a proposal.
    pub resume: bool,
    /// A bell shows the session as `Blocked` until the person types.
    pub bell_needs_person: bool,
    /// OSC 9 and 777 show the session as `Blocked` until the person types.
    pub notification_needs_person: bool,
}

impl Default for StatusRules {
    fn default() -> Self {
        Self {
            program_status: true,
            titles: true,
            resume: true,
            bell_needs_person: false,
            notification_needs_person: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct TerminalOptions {
    /// `None` is the person's shell: `$SHELL`, on Windows PowerShell.
    pub program: Option<String>,
    pub args: Vec<String>,
    /// `None` is the folder of the session.
    pub cwd: Option<PathBuf>,
    /// Added to the few variables that are inherited.
    pub env: Vec<(String, String)>,
    pub cols: u16,
    pub rows: u16,
    /// Memory for the lines above the screen. 0 keeps none.
    pub scrollback_bytes: usize,
    pub status_rules: StatusRules,
}

impl Default for TerminalOptions {
    fn default() -> Self {
        Self {
            program: None,
            args: Vec::new(),
            cwd: None,
            env: Vec::new(),
            cols: 80,
            rows: 24,
            scrollback_bytes: 8 * 1024 * 1024,
            status_rules: StatusRules::default(),
        }
    }
}

/// How long `screen` waits for a piece of output that is on its way to the clients.
const IN_FLIGHT_WAIT: Duration = Duration::from_millis(20);

struct State {
    emulator: Emulator,
    /// A piece has been filtered and is being emitted; the screen does not hold it yet.
    in_flight: bool,
}

/// No lock of ours is held while the session is called, because the session calls `screen` while
/// holding its own.
struct Terminus {
    state: Mutex<State>,
    landed: Condvar,
}

type Shared = Arc<Terminus>;

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panic elsewhere must not take the terminal of the person with it.
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Looks at a terminal while or after it runs.
#[derive(Clone)]
pub struct TerminalHandle(Shared);

impl TerminalHandle {
    /// Plain text without control characters. Foreign text: the program chose it.
    #[must_use]
    pub fn text(&self, range: TextRange) -> String {
        text::text(&mut lock(&self.0.state).emulator.vt().term, range)
    }

    /// Commands of a shell that sends OSC 133, oldest first.
    #[must_use]
    pub fn command_blocks(&self) -> Vec<CommandBlock> {
        lock(&self.0.state).emulator.blocks()
    }

    /// The whole terminal as a `SessionEvent::Screen`. It does not call the session.
    ///
    /// Made for a session that calls it while holding the lock its `emit` takes: then it holds
    /// exactly the output emitted before, and what follows continues it. It waits a moment for a
    /// piece that is being emitted; one that waits for that very lock is left out, as it will
    /// arrive as output.
    #[must_use]
    pub fn screen(&self) -> SessionEvent {
        let state = lock(&self.0.state);
        let (mut state, _) = self
            .0
            .landed
            .wait_timeout_while(state, IN_FLIGHT_WAIT, |state| state.in_flight)
            .unwrap_or_else(PoisonError::into_inner);
        let (cols, rows) = state.emulator.size();
        SessionEvent::Screen { cols, rows, data: STANDARD.encode(replay::replay(state.emulator.vt())) }
    }
}

pub struct Terminal {
    options: TerminalOptions,
    shared: Shared,
}

impl Terminal {
    /// Nothing is started until [`Body::run`].
    #[must_use]
    pub fn new(options: TerminalOptions) -> Self {
        let resume = resume::Resume::new(None, String::new());
        let emulator =
            Emulator::new(options.cols, options.rows, options.scrollback_bytes, options.status_rules, resume);
        let state = State { emulator, in_flight: false };
        Self { options, shared: Arc::new(Terminus { state: Mutex::new(state), landed: Condvar::new() }) }
    }

    #[must_use]
    pub fn handle(&self) -> TerminalHandle {
        TerminalHandle(Arc::clone(&self.shared))
    }
}

impl Body for Terminal {
    fn screen(&self) -> Option<Box<dyn Fn() -> SessionEvent + Send + Sync>> {
        let handle = self.handle();
        Some(Box::new(move || handle.screen()))
    }

    fn run(self: Box<Self>, session: Arc<dyn Session>) -> Exit {
        run::run(self.options, self.shared, session)
    }
}
