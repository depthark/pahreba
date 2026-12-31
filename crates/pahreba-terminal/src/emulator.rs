//! The state of one terminal: what is on its screen and what its program said about itself.

use std::time::{SystemTime, UNIX_EPOCH};

use alacritty_terminal::{
    Term,
    grid::Dimensions,
    term::{Config, cell::Cell},
    vte::ansi::Processor,
};
use pahreba_contracts::SessionState;

use crate::{
    StatusRules,
    blocks::{Blocks, CommandBlock},
    clean::clean,
    resume::Resume,
    scan::{Scanner, Sink},
    status::{QUERY_REPLY, Records},
    vt::{Replies, Vt},
};

/// Largest number of columns or rows.
pub(crate) const MAX_SIZE: u16 = 1000;
const MAX_HISTORY_LINES: usize = 1_000_000;
const MAX_TITLE: usize = 200;

/// Size limited to what the grid can hold.
pub(crate) fn clamp(cols: u16, rows: u16) -> (u16, u16) {
    (cols.clamp(2, MAX_SIZE), rows.clamp(1, MAX_SIZE))
}

struct Size {
    cols: usize,
    rows: usize,
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows
    }

    fn screen_lines(&self) -> usize {
        self.rows
    }

    fn columns(&self) -> usize {
        self.cols
    }
}

/// Lines of scrollback that fit into `bytes` at this width.
fn history_lines(bytes: usize, cols: u16) -> usize {
    let line = usize::from(cols) * size_of::<Cell>() + 32;
    (bytes / line).min(MAX_HISTORY_LINES)
}

fn config(scrollback: usize, cols: u16) -> Config {
    Config { scrolling_history: history_lines(scrollback, cols), ..Config::default() }
}

/// One step for the emulator, kept until the piece has been given to the clients.
enum Step {
    Bytes(Vec<u8>),
    Osc(Vec<u8>, usize),
}

/// A piece of output after the filter.
#[derive(Default)]
pub(crate) struct Piece {
    /// Bytes for the clients.
    pub(crate) client: Vec<u8>,
    steps: Vec<Step>,
}

impl Sink for Piece {
    fn emulator(&mut self, bytes: &[u8]) {
        match self.steps.last_mut() {
            Some(Step::Bytes(run)) => run.extend_from_slice(bytes),
            _ => self.steps.push(Step::Bytes(bytes.to_vec())),
        }
    }

    fn client(&mut self, bytes: &[u8]) {
        self.client.extend_from_slice(bytes);
    }

    /// Only what cannot make a client's terminal answer, store or load something goes on to it.
    fn osc(&mut self, body: &[u8], length: usize) {
        let text = String::from_utf8_lossy(body);
        let (code, rest) = text.split_once(';').unwrap_or((&text, ""));
        match code {
            "0" | "2" => self.send_osc(&format!("{code};{}", clean(rest, MAX_TITLE))),
            "8" | "9" | "133" | "777" => self.send_osc(&text),
            _ => {}
        }
        self.steps.push(Step::Osc(body.to_vec(), length));
    }
}

impl Piece {
    fn send_osc(&mut self, body: &str) {
        let body: String = body.chars().filter(|c| !c.is_control()).collect();
        self.client.extend_from_slice(b"\x1b]");
        self.client.extend_from_slice(body.as_bytes());
        self.client.extend_from_slice(b"\x1b\\");
    }
}

/// What one piece of output means for the others.
#[cfg(test)]
pub(crate) struct Fed {
    pub(crate) client: Vec<u8>,
    pub(crate) reply: Vec<u8>,
}

struct Core {
    parser: Processor,
    vt: Vt,
    blocks: Blocks,
    records: Records,
    resume: Resume,
    rules: StatusRules,
    title: Option<String>,
    /// A bell or notification that the rules count as "needs the person".
    attention: bool,
    replies: Replies,
    /// Answers of this program's own questions that the grid does not give.
    reply: Vec<u8>,
}

impl Core {
    fn bytes(&mut self, bytes: &[u8]) {
        self.parser.advance(&mut self.vt, bytes);
        // Synchronized updates would hold bytes back in a second buffer. Clients do their own.
        self.parser.stop_sync(&mut self.vt);
        if std::mem::take(&mut self.vt.bell) && self.rules.bell_needs_person {
            self.attention = true;
        }
        if std::mem::take(&mut self.vt.reset) {
            self.records.clear();
        }
    }

    fn osc(&mut self, body: &[u8], length: usize) {
        let text = String::from_utf8_lossy(body);
        let (code, rest) = text.split_once(';').unwrap_or((&text, ""));
        match code {
            "0" | "2" => self.set_title(rest),
            "7501" => self.program_status(rest, length),
            "7577" if self.rules.resume => self.resume.report(rest, length, now()),
            "133" => self.shell_mark(rest),
            // `9;4` is a progress bar, everything else a notification.
            "9" => self.notified(!rest.starts_with("4;")),
            "777" => self.notified(rest.starts_with("notify;")),
            _ => {}
        }
    }

    fn set_title(&mut self, title: &str) {
        if self.rules.titles {
            let title = clean(title, MAX_TITLE);
            self.title = (!title.is_empty()).then_some(title);
        }
    }

    fn notified(&mut self, is_notification: bool) {
        if is_notification && self.rules.notification_needs_person {
            self.attention = true;
        }
    }

    fn program_status(&mut self, body: &str, length: usize) {
        if !self.rules.program_status {
        } else if body == "?" {
            self.reply.extend_from_slice(QUERY_REPLY);
        } else {
            self.records.report(body, length);
        }
    }

    fn shell_mark(&mut self, body: &str) {
        if body.split(';').next() == Some("A") {
            self.records.prompt();
        }
        self.blocks.mark(body, &mut self.vt);
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub(crate) struct Emulator {
    scanner: Scanner,
    core: Core,
    scrollback: usize,
}

/// What lists show about a terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Shown {
    pub(crate) state: SessionState,
    pub(crate) title: Option<String>,
    pub(crate) resume: Option<Vec<String>>,
}

impl Emulator {
    pub(crate) fn new(cols: u16, rows: u16, scrollback: usize, rules: StatusRules, resume: Resume) -> Self {
        let (cols, rows) = clamp(cols, rows);
        let replies = Replies::default();
        let size = Size { cols: cols.into(), rows: rows.into() };
        let term = Term::new(config(scrollback, cols), &size, replies.clone());
        let core = Core {
            parser: Processor::new(),
            vt: Vt::new(term),
            blocks: Blocks::default(),
            records: Records::default(),
            resume,
            rules,
            title: None,
            attention: false,
            replies,
            reply: Vec::new(),
        };
        Self { scanner: Scanner::default(), core, scrollback }
    }

    /// First half of reading output: what clients get. The screen does not change yet.
    pub(crate) fn filter(&mut self, bytes: &[u8]) -> Piece {
        let mut piece = Piece::default();
        self.scanner.feed(bytes, &mut piece);
        piece
    }

    /// Second half: the screen and status follow. Returns what to type back into the program.
    pub(crate) fn apply(&mut self, piece: Piece) -> Vec<u8> {
        for step in piece.steps {
            match step {
                Step::Bytes(bytes) => self.core.bytes(&bytes),
                Step::Osc(body, length) => self.core.osc(&body, length),
            }
        }
        let mut reply = std::mem::take(&mut self.core.reply);
        reply.extend(self.core.replies.take());
        reply
    }

    #[cfg(test)]
    pub(crate) fn feed(&mut self, bytes: &[u8]) -> Fed {
        let piece = self.filter(bytes);
        let client = piece.client.clone();
        Fed { client, reply: self.apply(piece) }
    }

    /// The person typed: whatever asked for attention has it.
    pub(crate) fn attended(&mut self) {
        self.core.attention = false;
    }

    pub(crate) fn replace_resume(&mut self, resume: Resume) {
        self.core.resume = resume;
    }

    pub(crate) fn resize(&mut self, cols: u16, rows: u16) {
        let (cols, rows) = clamp(cols, rows);
        // First, so that widening never holds more than the limit.
        self.core.vt.term.set_options(config(self.scrollback, cols));
        self.core.vt.term.resize(Size { cols: cols.into(), rows: rows.into() });
        self.core.vt.region = None;
    }

    pub(crate) fn size(&self) -> (u16, u16) {
        let term = &self.core.vt.term;
        let narrow = |n: usize| u16::try_from(n).unwrap_or(MAX_SIZE);
        (narrow(term.columns()), narrow(term.screen_lines()))
    }

    pub(crate) fn shown(&self) -> Shown {
        let state = if self.core.attention { SessionState::Blocked } else { self.core.records.state() };
        Shown { state, title: self.core.title.clone(), resume: self.core.resume.command() }
    }

    pub(crate) fn blocks(&self) -> Vec<CommandBlock> {
        self.core.blocks.snapshot(&self.core.vt)
    }

    pub(crate) fn vt(&mut self) -> &mut Vt {
        &mut self.core.vt
    }
}
