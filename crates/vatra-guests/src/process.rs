//! The agent's process and its two pipes. Each pipe has its own thread, so that neither side can
//! stop the other.

use std::{
    io::{self, BufRead, BufReader, Read, Write},
    path::Path,
    process::{Child, Command, ExitStatus, Stdio},
    sync::mpsc::{SyncSender, sync_channel},
    thread,
    time::{Duration, Instant},
};

/// Longest message that is read. Diffs of large files fit.
pub(crate) const MAX_LINE: usize = 4 * 1024 * 1024;
/// After this much without the end of a line the agent is given up.
const MAX_ENDLESS: usize = 4 * MAX_LINE;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Read1 {
    Line(Vec<u8>),
    /// A line over the limit; it is dropped.
    TooLong,
    /// The output is closed, or there is no end to a line.
    Closed,
}

/// Reads lines and never holds more than one line of the limit.
pub(crate) fn read_lines(from: impl Read, max: usize, endless: usize, mut to: impl FnMut(Read1) -> bool) {
    let mut from = BufReader::new(from);
    let mut line = Vec::new();
    let mut dropped = 0;
    while let Ok(chunk) = from.fill_buf() {
        if chunk.is_empty() {
            break;
        }
        let end = chunk.iter().position(|&byte| byte == b'\n');
        let part = chunk.get(..end.unwrap_or(chunk.len())).unwrap_or_default();
        if dropped == 0 && line.len() + part.len() <= max {
            line.extend_from_slice(part);
        } else {
            dropped += line.len() + part.len();
            line.clear();
        }
        let used = end.map_or(chunk.len(), |at| at + 1);
        from.consume(used);
        if dropped > endless {
            break;
        }
        if end.is_some() {
            let read = if dropped > 0 { Read1::TooLong } else { Read1::Line(std::mem::take(&mut line)) };
            dropped = 0;
            if !to(read) {
                return;
            }
        }
    }
    to(Read1::Closed);
}

/// A running agent in its own process group. Dropping it kills the group.
pub(crate) struct Process {
    child: Child,
    input: Option<SyncSender<String>>,
}

impl Process {
    pub(crate) fn start<T: Send + 'static>(
        program: &Path,
        args: &[String],
        folder: &Path,
        env: &[(String, String)],
        events: SyncSender<T>,
        wrap: impl Fn(Read1) -> T + Send + 'static,
    ) -> io::Result<Self> {
        let mut command = Command::new(program);
        command
            .args(args)
            .current_dir(folder)
            .env_clear()
            .envs(env.iter().map(|(name, value)| (name, value)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // Logs of the agent can hold anything, tokens included.
            .stderr(Stdio::null());
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let mut child = command.spawn()?;
        let (input, lines) = sync_channel::<String>(1024);
        if let Some(mut stdin) = child.stdin.take() {
            thread::spawn(move || {
                for line in lines {
                    if stdin.write_all(line.as_bytes()).and_then(|()| stdin.flush()).is_err() {
                        break;
                    }
                }
            });
        }
        if let Some(stdout) = child.stdout.take() {
            thread::spawn(move || read_lines(stdout, MAX_LINE, MAX_ENDLESS, |read| events.send(wrap(read)).is_ok()));
        }
        Ok(Self { child, input: Some(input) })
    }

    /// `false` when the agent does not take its input any more.
    pub(crate) fn send(&self, message: &serde_json::Value) -> bool {
        self.input.as_ref().is_some_and(|input| input.try_send(format!("{message}\n")).is_ok())
    }

    /// Closes the input, gives the agent time to end and kills what is left of its group.
    pub(crate) fn end(&mut self, wait: Duration) -> Option<ExitStatus> {
        self.input = None;
        let deadline = Instant::now() + wait;
        let mut status = self.child.try_wait().ok().flatten();
        while status.is_none() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
            status = self.child.try_wait().ok().flatten();
        }
        self.kill();
        status
    }

    fn kill(&mut self) {
        // `killpg` needs `unsafe`; the program of the system does the same.
        #[cfg(unix)]
        {
            let group = format!("-{}", self.child.id());
            // It fails when the group is already empty, which is what we want.
            let _ = Command::new("/bin/kill")
                .args(["-KILL", "--", &group])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // After `end` there is nothing left, and the number may belong to another process.
        if self.input.is_some() {
            self.kill();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(input: &[u8]) -> Vec<Read1> {
        let mut all = Vec::new();
        read_lines(input, 4, 10, |read| {
            all.push(read);
            true
        });
        all
    }

    #[test]
    fn long_and_endless_lines_are_bounded() {
        let line = |text: &str| Read1::Line(text.into());
        assert_eq!(read(b"ab\ncdefg\nhi\n"), [line("ab"), Read1::TooLong, line("hi"), Read1::Closed]);
        assert_eq!(read(&[b'x'; 100]), [Read1::Closed]);
        assert_eq!(read(b"half"), [Read1::Closed]);
    }
}
