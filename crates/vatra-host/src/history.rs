//! Reading `events.jsonl`. Line n holds the event with number n.

use std::{
    fs::File,
    io::{self, BufRead, BufReader},
    path::Path,
};

use crate::store;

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
