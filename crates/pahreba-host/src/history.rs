//! Reading `events.jsonl`. Line n holds the event with number n.

use std::{
    fs::File,
    io::{self, BufRead, BufReader},
    path::Path,
};

use pahreba_contracts::{SessionEvent, session::FromSession};

use crate::{Context, Error, store};

/// Where the history of a session that is over ends.
#[derive(Debug, Default)]
pub struct Tail {
    /// Number of the last event.
    pub seq: u64,
    /// A question that the process did not live to see answered.
    pub open: Option<u64>,
}

/// Cuts off a line that the end of the process left unfinished, and finds the end.
pub fn repair(dir: &Path) -> io::Result<Tail> {
    let path = dir.join(store::EVENTS);
    let mut reader = match File::open(&path) {
        Ok(file) => BufReader::new(file),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Tail::default()),
        Err(error) => return Err(error),
    };
    let (mut tail, mut whole, mut line) = (Tail::default(), 0, Vec::new());
    while reader.read_until(b'\n', &mut line)? > 0 && line.last() == Some(&b'\n') {
        whole += line.len() as u64;
        tail.seq += 1;
        if let Ok(FromSession::Event { event, .. }) = serde_json::from_slice(&line) {
            match *event {
                SessionEvent::Ask { ask, .. } => tail.open = Some(ask),
                SessionEvent::Answered { .. } => tail.open = None,
                _ => {}
            }
        }
        line.clear();
    }
    if !line.is_empty() {
        File::options().write(true).open(&path)?.set_len(whole)?;
    }
    Ok(tail)
}

pub struct History {
    reader: Option<BufReader<File>>,
    /// Number of the last line returned or skipped.
    at: u64,
    half: Vec<u8>,
}

impl History {
    pub fn open(dir: &Path) -> io::Result<Self> {
        let reader = match File::open(dir.join(store::EVENTS)) {
            Ok(file) => Some(BufReader::new(file)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        Ok(Self { reader, at: 0, half: Vec::new() })
    }

    /// The next whole line with a number above `after` and at most `upto`, with its newline.
    /// A line without one was cut off by the end of the process and does not count.
    pub fn line(&mut self, after: u64, upto: u64) -> io::Result<Option<String>> {
        let Some(reader) = &mut self.reader else { return Ok(None) };
        while self.at < upto {
            reader.read_until(b'\n', &mut self.half)?;
            if self.half.last() != Some(&b'\n') {
                return Ok(None);
            }
            self.at += 1;
            let line = std::mem::take(&mut self.half);
            if self.at > after
                && let Ok(line) = String::from_utf8(line)
            {
                return Ok(Some(line));
            }
        }
        Ok(None)
    }
}

/// One saved event of a session.
pub struct Saved {
    pub at_ms: u64,
    pub event: SessionEvent,
    /// The line as it lies on the disk, without its newline.
    pub line: String,
}

/// The saved history of a session, running or over. Only reads: nothing is started or woken. A line
/// that is damaged or not yet finished is left out.
pub fn saved(folder: &Path, id: &str) -> Result<Vec<Saved>, Error> {
    let mut history = History::open(&store::session_dir(folder, id)?).context("read the history")?;
    let mut all = Vec::new();
    while let Some(line) = history.line(0, u64::MAX).context("read the history")? {
        if let Ok(FromSession::Event { at_ms, event, .. }) = serde_json::from_str(&line) {
            all.push(Saved { at_ms, event: *event, line: line.trim_end().to_owned() });
        }
    }
    Ok(all)
}
