//! The other side: start a session, find it, follow it.

use std::{
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};

use vatra_contracts::{
    SessionInfo, SessionState,
    session::{FromSession, PROTOCOL, ToSession},
};

use crate::{Context, Error, history::History, net, server::LAST_LINES, store};

/// Longest line a session may send: a screen or the result of a tool can be big.
const MAX_SESSION_LINE: u64 = 64 * 1024 * 1024;
const POLL: Duration = Duration::from_millis(10);

enum Source {
    Live(BufReader<net::Reader>),
    /// The process is gone: what it wrote.
    Saved(History, u64),
    /// Nothing more will come.
    End,
}

/// A session being followed. Dropping it leaves the session running.
pub struct Connection {
    /// As it was when the connection was made.
    pub info: SessionInfo,
    source: Source,
    writer: Option<Arc<Mutex<net::Writer>>>,
}

/// Sends messages to a session, from any thread.
#[derive(Clone)]
pub struct Sender(Option<Arc<Mutex<net::Writer>>>);

impl Sender {
    pub fn send(&self, message: &ToSession) -> Result<(), Error> {
        let writer = self.0.as_ref().ok_or(Error::NotRunning)?;
        let mut line = serde_json::to_vec(message).map_err(io::Error::from).context("write a message")?;
        line.push(b'\n');
        let mut writer = writer.lock().unwrap_or_else(PoisonError::into_inner);
        writer.write_all(&line).map_err(|_| Error::NotRunning)
    }

    /// Says that nothing more comes. The session takes what was sent before, then ends the
    /// connection, so that a thread waiting in [`Connection::recv`] comes back. It goes on itself.
    /// UNVERIFIED on Windows: a pipe cannot be closed by half, so nothing happens there.
    pub fn finish(&self) {
        if let Some(writer) = &self.0 {
            net::finish(&writer.lock().unwrap_or_else(PoisonError::into_inner));
        }
    }
}

impl Connection {
    #[must_use]
    pub fn sender(&self) -> Sender {
        Sender(self.writer.clone())
    }

    /// The next message; waits for it. `None` when nothing more will come. When that happens without
    /// an `Ended` event, [`find`] tells whether the session was lost.
    pub fn recv(&mut self) -> Result<Option<FromSession>, Error> {
        let line = match &mut self.source {
            Source::Live(reader) => {
                let mut line = Vec::new();
                match reader.by_ref().take(MAX_SESSION_LINE).read_until(b'\n', &mut line) {
                    Ok(_) if line.last() == Some(&b'\n') => line,
                    Ok(_) => return Ok(None),
                    // A session that is gone: reset on Unix, broken pipe on Windows.
                    Err(error)
                        if matches!(error.kind(), io::ErrorKind::ConnectionReset | io::ErrorKind::BrokenPipe) =>
                    {
                        return Ok(None);
                    }
                    Err(error) => return Err(error).context("read from the session"),
                }
            }
            Source::Saved(history, after) => match history.line(*after, u64::MAX).context("read the history")? {
                Some(line) => line.into_bytes(),
                None => {
                    self.source = Source::End;
                    return Ok(Some(FromSession::Current));
                }
            },
            Source::End => return Ok(None),
        };
        serde_json::from_slice(&line).map(Some).map_err(io::Error::from).context("understand the session")
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        if let Some(writer) = &self.writer {
            net::close(&writer.lock().unwrap_or_else(PoisonError::into_inner));
        }
    }
}

fn live(dir: &Path, after: Option<u64>) -> Result<Connection, Error> {
    let (reader, mut writer) = net::connect(dir).context("reach the session")?;
    let mut line = serde_json::to_vec(&ToSession::Hello { v: PROTOCOL, after })
        .map_err(io::Error::from)
        .context("write a message")?;
    line.push(b'\n');
    writer.write_all(&line).context("reach the session")?;
    let mut connection = Connection {
        // Replaced by the welcome below.
        info: store::load(dir).ok_or(Error::NotRunning)?,
        source: Source::Live(BufReader::new(reader)),
        writer: Some(Arc::new(Mutex::new(writer))),
    };
    match connection.recv()? {
        // Another session behind this socket would get answers meant for this one.
        Some(FromSession::Welcome { v: PROTOCOL, info }) if info.id == connection.info.id => connection.info = *info,
        Some(FromSession::Refused { why }) => return Err(Error::Refused(why)),
        _ => return Err(Error::NotRunning),
    }
    Ok(connection)
}

/// Follows a session: the saved events after `after`, then what happens. For a session whose
/// process is gone, only the saved ones.
pub fn connect(folder: &Path, id: &str, after: Option<u64>) -> Result<Connection, Error> {
    let dir = store::session_dir(folder, id)?;
    let gone = || Error::NoSession(id.to_owned());
    let mut info = store::load(&dir).ok_or_else(gone)?;
    if info.state.is_live() {
        match live(&dir, after) {
            Ok(connection) => return Ok(connection),
            // It may have ended just now; if not, the error stands.
            Err(error) => {
                info = store::load(&dir).ok_or_else(gone)?;
                if info.state.is_live() {
                    return Err(error);
                }
            }
        }
    }
    let history = History::open(&dir).context("read the history")?;
    Ok(Connection { info, source: Source::Saved(history, after.unwrap_or(0)), writer: None })
}

/// By id, name, or a start of an id that only one session has.
pub fn find(folder: &Path, query: &str) -> Result<SessionInfo, Error> {
    let all = store::list(folder)?;
    let exact = all.iter().find(|s| s.id == query).or_else(|| all.iter().find(|s| s.name == query));
    if let Some(found) = exact {
        return Ok(found.clone());
    }
    let mut starting = all.iter().filter(|s| !query.is_empty() && s.id.starts_with(query));
    match (starting.next(), starting.next()) {
        (Some(one), None) => Ok(one.clone()),
        (Some(_), Some(_)) => Err(Error::Ambiguous(query.to_owned())),
        _ => Err(Error::NoSession(query.to_owned())),
    }
}

/// A session says that it is over before its process is gone: it may still hand out its last lines.
fn wait_until_gone(dir: &Path, info: &SessionInfo) -> Result<(), Error> {
    let deadline = Instant::now() + LAST_LINES + Duration::from_secs(2);
    while store::is_held(dir) {
        if info.state.is_live() || Instant::now() > deadline {
            return Err(Error::StillRunning);
        }
        thread::sleep(POLL);
    }
    Ok(())
}

/// Deletes a session that is over, with its history.
pub fn remove(folder: &Path, id: &str) -> Result<(), Error> {
    let dir = store::session_dir(folder, id)?;
    let info = store::load(&dir).ok_or_else(|| Error::NoSession(id.to_owned()))?;
    wait_until_gone(&dir, &info)?;
    net::clean_up(&dir);
    std::fs::remove_dir_all(&dir).context("remove the session")
}

/// Tells when the list of sessions changes. It looks every 300 ms.
pub struct Watcher {
    folder: PathBuf,
    last: Option<Vec<SessionInfo>>,
}

#[must_use]
pub fn watch(folder: &Path) -> Watcher {
    Watcher { folder: folder.to_owned(), last: None }
}

impl Watcher {
    /// The new list as soon as it differs from the one returned last (the first call returns at
    /// once), or `None` after `wait`.
    pub fn next(&mut self, wait: Duration) -> Result<Option<Vec<SessionInfo>>, Error> {
        let start = Instant::now();
        loop {
            let now = store::list(&self.folder)?;
            if self.last.as_ref() != Some(&now) {
                self.last = Some(now.clone());
                return Ok(Some(now));
            }
            let rest = wait.saturating_sub(start.elapsed());
            if rest.is_zero() {
                return Ok(None);
            }
            thread::sleep(rest.min(Duration::from_millis(300)));
        }
    }
}

/// Makes `command` start apart from this process: closing the terminal does not reach it, and it
/// inherits only its input and output.
pub fn detach(command: &mut Command) {
    #[cfg(unix)]
    crate::sys::detach(command);
    #[cfg(windows)]
    {
        // DETACHED_PROCESS and CREATE_NEW_PROCESS_GROUP: no console, no Ctrl+C from ours.
        std::os::windows::process::CommandExt::creation_flags(command, 0x0000_0008 | 0x0000_0200);
    }
}

/// The end of what a session wrote before it could say anything properly.
fn early_words(log: &Path) -> String {
    let read = || -> io::Result<Vec<u8>> {
        let mut file = std::fs::File::open(log)?;
        let length = file.metadata()?.len();
        file.seek(SeekFrom::Start(length.saturating_sub(2000)))?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    String::from_utf8_lossy(&read().unwrap_or_default()).trim().to_owned()
}

/// Starts `command` as the process of the session `id`, detached from this one, and waits until the
/// session answers. The command must call [`crate::serve`] with the same folder and id. Its input and
/// output are replaced.
pub fn start(folder: &Path, id: &str, command: Command, limit: Duration) -> Result<SessionInfo, Error> {
    if store::session_dir(folder, id)?.join(store::INFO).exists() {
        return Err(Error::Exists(id.to_owned()));
    }
    launch(folder, id, command, limit, None)
}

/// Like [`start`], for a session that is over. The command must call [`crate::serve_again`].
pub fn start_again(folder: &Path, id: &str, command: Command, limit: Duration) -> Result<SessionInfo, Error> {
    let dir = store::session_dir(folder, id)?;
    let before = store::load(&dir).ok_or_else(|| Error::NoSession(id.to_owned()))?;
    wait_until_gone(&dir, &before)?;
    // What the last process said when it started is no news.
    drop(std::fs::remove_file(dir.join(store::EARLY_LOG)));
    launch(folder, id, command, limit, Some(before.changed_ms))
}

fn launch(
    folder: &Path,
    id: &str,
    mut command: Command,
    limit: Duration,
    before: Option<u64>,
) -> Result<SessionInfo, Error> {
    let dir = store::session_dir(folder, id)?;
    store::private_folder(folder).context("make the sessions folder")?;
    store::private_folder(&dir).context("make the folder of the session")?;
    let log_path = dir.join(store::EARLY_LOG);
    let log = store::private_file().append(true).create(true).open(&log_path).context("make a log")?;
    let errors = log.try_clone().context("make a log")?;
    command.stdin(Stdio::null()).stdout(log).stderr(errors);
    detach(&mut command);
    let mut child = command.spawn().context("start the session process")?;
    let answer = await_answer(&dir, &mut child, limit, before);
    match answer {
        Ok(info) => {
            // Takes the exit status when the time comes, so that no dead entry stays behind.
            drop(thread::Builder::new().spawn(move || child.wait()));
            Ok(info)
        }
        Err(why) => {
            drop(child.kill());
            drop(child.wait());
            let words = early_words(&log_path);
            if !dir.join(store::INFO).exists() {
                drop(std::fs::remove_dir_all(&dir));
            }
            Err(Error::Start(if words.is_empty() { why } else { format!("{why}: {words}") }))
        }
    }
}

/// `before` is when an earlier process of the session last changed its info.
fn await_answer(dir: &Path, child: &mut Child, limit: Duration, before: Option<u64>) -> Result<SessionInfo, String> {
    let deadline = Instant::now() + limit;
    loop {
        // Asked before looking, so that a process that wrote and left is still seen.
        let exited = child.try_wait().map_err(|e| e.to_string())?;
        if let Some(info) = store::load(dir).filter(|info| Some(info.changed_ms) != before) {
            // A very short task may be over already.
            if !info.state.is_live() && info.state != SessionState::Lost {
                return Ok(info);
            }
            if let Ok(connection) = live(dir, Some(u64::MAX)) {
                return Ok(connection.info.clone());
            }
        }
        if let Some(status) = exited {
            return Err(format!("its process ended with {status}"));
        }
        if Instant::now() > deadline {
            return Err(format!("it did not answer within {limit:?}"));
        }
        thread::sleep(POLL);
    }
}
