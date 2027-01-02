//! The session process: its folder, its socket and one pair of threads per client.

use std::{
    fs::File,
    io::{self, BufRead, BufReader, Read, Write},
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use stayput_contracts::{
    Body, Exit, Session, SessionEvent, SessionInfo, SessionKind, SessionState,
    session::{FromSession, Input, MAX_TAG, PROTOCOL, Refusal, ToSession},
};

use crate::{
    Context, Error, MAX_CLIENT_LINE, MAX_CLIENTS,
    history::{History, Tail, repair},
    hub::Hub,
    net,
    outbox::{Next, Outbox},
    store,
};

const HELLO_TIME: Duration = Duration::from_secs(5);
/// How long one write to a client may stand still.
const WRITE_TIME: Duration = Duration::from_secs(5);
/// How long the ending session waits for its clients to take the last lines.
pub(crate) const LAST_LINES: Duration = Duration::from_secs(3);
const SOCKET_CHECK: Duration = Duration::from_secs(2);

/// What a new session is.
pub struct Options {
    /// The folder of all sessions, usually [`crate::default_folder`].
    pub sessions: PathBuf,
    pub id: String,
    /// Wanted name; a number is added when it is taken.
    pub name: String,
    pub kind: SessionKind,
    /// The folder the work is done in.
    pub folder: String,
    pub branch: Option<String>,
    pub model: Option<String>,
    pub task: Option<String>,
    pub resume: Option<Vec<String>>,
}

/// Runs `body` as a session in this process and returns when it has ended. The body runs on the
/// calling thread. The body emits `Said` at the moment it hands a message to its
/// agent; `serve` only delivers it. The closure given to `update` or `screen` must not call the
/// session. `resume` is only what the caller or the body sets.
///
/// A session that cannot be set up is reported on stderr, which [`crate::start`] keeps.
pub fn serve(options: Options, body: Box<dyn Body>) -> Exit {
    reported(run(options, body, false))
}

/// Like [`serve`], for a session that is over: it goes on under the same id and name, and its history
/// grows.
pub fn serve_again(options: Options, body: Box<dyn Body>) -> Exit {
    reported(run(options, body, true))
}

fn reported(result: Result<Exit, Error>) -> Exit {
    match result {
        Ok(exit) => exit,
        Err(error) => {
            drop(writeln!(io::stderr(), "stayput: the session cannot start: {error}"));
            Exit::Error
        }
    }
}

struct Server {
    hub: Arc<Hub>,
    clients: AtomicUsize,
    closing: AtomicBool,
}

fn run(options: Options, body: Box<dyn Body>, again: bool) -> Result<Exit, Error> {
    let dir = store::session_dir(&options.sessions, &options.id)?;
    store::private_folder(&options.sessions).context("make the sessions folder")?;
    store::private_folder(&dir).context("make the folder of the session")?;
    let _lock = store::hold_lock(&dir).context("lock the session")?;
    let before = store::load_ended(&dir);
    match &before {
        None if again => return Err(Error::NoSession(options.id)),
        None if dir.join(store::INFO).exists() => return Err(Error::Exists(options.id)),
        Some(_) if !again => return Err(Error::Exists(options.id)),
        _ => {}
    }
    let tail = if again { repair(&dir).context("read the history")? } else { Tail::default() };
    #[cfg(unix)]
    crate::sys::survive_hangup();

    let log =
        store::private_file().append(true).create(true).open(dir.join(store::EVENTS)).context("make the history")?;
    if again {
        // A killed process leaves its socket behind. We hold the lock, so nobody uses it.
        net::clean_up(&dir);
    }
    let listener = net::Listener::bind(&dir).context("open the socket of the session")?;
    let info = publish(&options, &dir, before)?;
    let hub = Hub::new(options.sessions, dir.clone(), info, log, tail, body.screen());
    let server = Arc::new(Server { hub: hub.clone(), clients: AtomicUsize::new(0), closing: AtomicBool::new(false) });

    let merger = hub.clone();
    thread::Builder::new().spawn(move || merger.merge_loop()).context("start a thread")?;
    let acceptor = Acceptor::start(server.clone(), listener)?;

    let session: Arc<dyn Session> = hub.clone();
    let exit = catch_unwind(AssertUnwindSafe(|| body.run(session))).unwrap_or(Exit::Error);
    let exit = hub.finish(exit);

    let deadline = Instant::now() + LAST_LINES;
    while server.clients.load(Ordering::Acquire) > 0 && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    acceptor.close();
    net::clean_up(&dir);
    Ok(exit)
}

/// The info of a session that works, with a free name. The caller holds the names lock.
fn described(options: &Options, wanted: &str, started_ms: u64) -> Result<SessionInfo, Error> {
    Ok(SessionInfo {
        id: options.id.clone(),
        name: store::unique_name(&options.sessions, wanted, &options.id)?,
        kind: options.kind.clone(),
        state: SessionState::Working,
        folder: options.folder.clone(),
        branch: options.branch.clone(),
        model: options.model.clone(),
        title: None,
        task: options.task.clone(),
        resume: options.resume.clone(),
        started_ms,
        changed_ms: store::now_ms(),
        exit: None,
    })
}

/// Writes the first `info.json`, under the names lock.
fn publish(options: &Options, dir: &Path, before: Option<SessionInfo>) -> Result<SessionInfo, Error> {
    let _names = store::lock_names(&options.sessions).context("lock the names")?;
    let (wanted, started_ms) =
        before.map_or_else(|| (options.name.clone(), store::now_ms()), |before| (before.name, before.started_ms));
    let info = described(options, &wanted, started_ms)?;
    store::write_info(dir, &info).context("write the info of the session")?;
    Ok(info)
}

/// Writes a session that is over without a process, with `history` as what happened in it, such as
/// a copy of another one. It can be shown and woken like any other.
pub fn create_over(options: &Options, history: Vec<(u64, SessionEvent)>) -> Result<SessionInfo, Error> {
    let dir = store::session_dir(&options.sessions, &options.id)?;
    store::private_folder(&options.sessions).context("make the sessions folder")?;
    store::private_folder(&dir).context("make the folder of the session")?;
    if dir.join(store::INFO).exists() {
        return Err(Error::Exists(options.id.clone()));
    }
    let mut lines = Vec::new();
    for (seq, (at_ms, event)) in (1..).zip(history) {
        let message = FromSession::Event { seq: Some(seq), at_ms, event: Box::new(event) };
        serde_json::to_writer(&mut lines, &message).map_err(io::Error::from).context("write the history")?;
        lines.push(b'\n');
    }
    store::write_private(&dir.join(store::EVENTS), &lines).context("write the history")?;
    let _names = store::lock_names(&options.sessions).context("lock the names")?;
    let info = SessionInfo {
        state: SessionState::Done,
        exit: Some(Exit::Done),
        ..described(options, &options.name, store::now_ms())?
    };
    // Last: without it the folder is not yet a session.
    store::write_info(&dir, &info).context("write the info of the session")?;
    Ok(info)
}

/// The thread that lets clients in, and on Unix the one that keeps the socket in place.
struct Acceptor {
    server: Arc<Server>,
    listener: Arc<net::Listener>,
}

impl Acceptor {
    fn start(server: Arc<Server>, listener: net::Listener) -> Result<Self, Error> {
        let listener = Arc::new(listener);
        spawn_accept(server.clone(), listener.clone()).context("start a thread")?;
        // Only a socket outside our folder can be taken away by the system.
        if cfg!(unix) && !listener.path().starts_with(&server.hub.dir) {
            let (server, mut current) = (server.clone(), listener.clone());
            let keep = move || {
                while !server.closing.load(Ordering::Acquire) {
                    thread::sleep(SOCKET_CHECK);
                    if current.gone()
                        && !server.closing.load(Ordering::Acquire)
                        && let Ok(new) = current.rebind()
                    {
                        current = Arc::new(new);
                        drop(spawn_accept(server.clone(), current.clone()));
                    }
                }
            };
            thread::Builder::new().spawn(keep).context("start a thread")?;
        }
        Ok(Self { server, listener })
    }

    fn close(&self) {
        self.server.closing.store(true, Ordering::Release);
        self.listener.wake();
    }
}

fn spawn_accept(server: Arc<Server>, listener: Arc<net::Listener>) -> io::Result<()> {
    let accept = move || {
        loop {
            let accepted = listener.accept();
            if server.closing.load(Ordering::Acquire) {
                return;
            }
            match accepted {
                Ok((reader, writer)) => admit(&server, reader, writer),
                // Out of descriptors, or somebody who is not us: go on, but not in a tight loop.
                Err(_) => thread::sleep(Duration::from_millis(50)),
            }
        }
    };
    thread::Builder::new().spawn(accept).map(drop)
}

/// Counts a client for as long as it lives.
struct Slot(Arc<Server>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.clients.fetch_sub(1, Ordering::AcqRel);
    }
}

fn admit(server: &Arc<Server>, reader: net::Reader, mut writer: net::Writer) {
    if server.clients.fetch_add(1, Ordering::AcqRel) >= MAX_CLIENTS {
        drop(Slot(server.clone()));
        // The contract has no word for "too many"; the client sees a refusal and the end.
        drop(write_now(&mut writer, &FromSession::Refused { why: Refusal::TooMany }));
        net::close(&writer);
        return;
    }
    let slot = Slot(server.clone());
    let serving = move || serve_client(&slot, reader, writer);
    drop(thread::Builder::new().spawn(serving));
}

fn write_now(writer: &mut net::Writer, message: &FromSession) -> io::Result<()> {
    net::write_timeout(writer, Some(WRITE_TIME))?;
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    writer.write_all(&line)
}

enum Line {
    Whole(Vec<u8>),
    TooLong,
    End,
}

fn read_line(reader: &mut impl BufRead) -> Line {
    let mut line = Vec::new();
    let most = MAX_CLIENT_LINE as u64 + 1;
    match reader.by_ref().take(most).read_until(b'\n', &mut line) {
        Ok(_) if line.last() == Some(&b'\n') => Line::Whole(line),
        Ok(_) if line.len() > MAX_CLIENT_LINE => Line::TooLong,
        _ => Line::End,
    }
}

/// The first line must be a `Hello` in our version.
fn greet(reader: &mut BufReader<net::Reader>) -> Result<Option<u64>, Option<Refusal>> {
    // Fails when the client is gone already.
    net::read_timeout(reader.get_ref(), Some(HELLO_TIME)).map_err(|_| None)?;
    let line = match read_line(reader) {
        Line::Whole(line) => line,
        Line::TooLong => return Err(Some(Refusal::BadMessage)),
        Line::End => return Err(None),
    };
    net::read_timeout(reader.get_ref(), None).map_err(|_| None)?;
    match serde_json::from_slice(&line) {
        Ok(ToSession::Hello { v: PROTOCOL, after }) => Ok(after),
        Ok(ToSession::Hello { .. }) => Err(Some(Refusal::OtherVersion)),
        _ => Err(Some(Refusal::BadMessage)),
    }
}

fn serve_client(slot: &Slot, reader: net::Reader, mut writer: net::Writer) {
    let hub = &slot.0.hub;
    let mut reader = BufReader::new(reader);
    let after = match greet(&mut reader) {
        Ok(after) => after,
        Err(why) => {
            if let Some(why) = why {
                drop(write_now(&mut writer, &FromSession::Refused { why }));
            }
            net::close(&writer);
            return;
        }
    };
    let outbox = Arc::new(Outbox::default());
    let writing = {
        let (hub, outbox) = (hub.clone(), outbox.clone());
        thread::Builder::new().spawn(move || {
            drop(write_client(&hub, &outbox, &mut writer, after));
            hub.leave(&outbox);
            net::close(&writer);
        })
    };
    let Ok(writing) = writing else { return };
    read_client(hub, &outbox, &mut reader);
    drop(writing.join());
}

/// Welcome, then the saved events after `after`, then what happens from now on.
fn write_client(hub: &Hub, outbox: &Arc<Outbox>, writer: &mut net::Writer, after: Option<u64>) -> io::Result<()> {
    write_now(writer, &FromSession::Welcome { v: PROTOCOL, info: Box::new(hub.info()) })?;
    let mut history = History::open(&hub.dir)?;
    let mut sent = after.unwrap_or(0).min(hub.last_seq());
    loop {
        let (upto, joined) = hub.join(outbox, sent);
        while let Some(line) = history.line(sent, upto)? {
            write_patiently(writer, outbox, line.as_bytes())?;
        }
        sent = upto;
        if joined {
            break;
        }
    }
    write_now(writer, &FromSession::Current)?;
    loop {
        match outbox.next() {
            Next::Line(line) => write_patiently(writer, outbox, line.as_bytes())?,
            Next::TooSlow => return refuse_slow(writer),
            Next::End => return Ok(()),
        }
    }
}

fn refuse_slow(writer: &mut net::Writer) -> io::Result<()> {
    write_now(writer, &FromSession::Refused { why: Refusal::TooSlow })
}

/// Like `write_all`, but gives up on a client that was marked slow and takes only a trickle.
fn write_patiently(writer: &mut net::Writer, outbox: &Outbox, mut bytes: &[u8]) -> io::Result<()> {
    let mut slow_since = None;
    while !bytes.is_empty() {
        match writer.write(bytes) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => bytes = &bytes[n..],
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
        if outbox.too_slow() && slow_since.get_or_insert_with(Instant::now).elapsed() > WRITE_TIME {
            return Err(io::ErrorKind::TimedOut.into());
        }
    }
    Ok(())
}

fn refuse(outbox: &Outbox, why: Refusal) {
    if let Ok(line) = serde_json::to_string(&FromSession::Refused { why }) {
        outbox.push((line + "\n").into());
    }
}

fn read_client(hub: &Arc<Hub>, outbox: &Arc<Outbox>, reader: &mut BufReader<net::Reader>) {
    loop {
        match read_line(reader) {
            Line::Whole(line) => {
                let handled =
                    serde_json::from_slice(&line).map_err(|_| Refusal::BadMessage).and_then(|m| handle(hub, m));
                if let Err(why) = handled {
                    refuse(outbox, why);
                }
            }
            // The rest of the line cannot be told from the next message.
            Line::TooLong => {
                refuse(outbox, Refusal::BadMessage);
                outbox.finish();
                return;
            }
            Line::End => {
                hub.leave(outbox);
                return;
            }
        }
    }
}

fn handle(hub: &Arc<Hub>, message: ToSession) -> Result<(), Refusal> {
    match message {
        ToSession::Hello { .. } => return Err(Refusal::BadMessage),
        ToSession::Say { tag: Some(tag), .. } if tag.len() > MAX_TAG => return Err(Refusal::BadMessage),
        ToSession::Say { text, when, tag } => {
            let bytes = text.len();
            hub.push_input(Input::Say { text, when, tag }, bytes);
        }
        ToSession::Type { data } => {
            let keys = STANDARD.decode(data).map_err(|_| Refusal::BadMessage)?;
            let bytes = keys.len();
            hub.push_input(Input::Type(keys), bytes);
        }
        ToSession::Resize { cols, rows } => hub.push_input(Input::Resize { cols, rows }, 0),
        ToSession::Answer { ask, answer } => return hub.answer(ask, answer),
        ToSession::Rename { name } => rename(hub, &name).map_err(|_| Refusal::BadMessage)?,
        ToSession::Stop => hub.stop(),
    }
    Ok(())
}

fn rename(hub: &Hub, wanted: &str) -> Result<(), Error> {
    if store::clean(wanted, 60).is_empty() {
        return Err(Error::Start("empty name".into()));
    }
    let _names: File = store::lock_names(&hub.folder).context("lock the names")?;
    let name = store::unique_name(&hub.folder, wanted, &hub.info().id)?;
    hub.rename(name);
    Ok(())
}
