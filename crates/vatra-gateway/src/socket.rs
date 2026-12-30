//! One client on the WebSocket: entering, rights, and passing messages between it and sessions.
//!
//! Each shown session has two threads: one waits for what the session says, one hands it what the
//! client says (a session holds back a client that types faster than it reads). Their queues are
//! short, so a slow browser fills nothing: the session drops the slow one and goes on.

use std::{
    collections::{HashMap, HashSet},
    net::IpAddr,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc as threads,
    },
    thread,
    time::Duration,
};

use axum::extract::ws::{Message, WebSocket};
use futures_util::{
    SinkExt, StreamExt,
    stream::{SplitSink, SplitStream},
};
use tokio::sync::{Semaphore, mpsc, watch};
use vatra_contracts::{
    gateway::{FromGateway, GATEWAY, GatewayError, Query, Reply, Right, Start, ToGateway},
    session::{FromSession, Refusal, ToSession, When},
};

use crate::{
    devices::clean,
    files,
    state::{Shared, Who},
};

const ENTER_TIME: Duration = Duration::from_secs(5);
/// A client that takes nothing for this long is dropped.
const SEND_TIME: Duration = Duration::from_secs(30);
const MAX_ENTER: usize = 4096;
/// Sessions one client may show at once.
const MAX_ATTACHED: usize = 32;
/// Messages waiting for one client.
const OUT_QUEUE: usize = 16;
/// Messages waiting for one session.
const IN_QUEUE: usize = 64;
/// Starts and questions of one client that run at once.
const MAX_ASKED: usize = 4;

type Sink = SplitSink<WebSocket, Message>;
type Live = Arc<Mutex<HashSet<u64>>>;

enum Out {
    Direct(Box<FromGateway>),
    /// From an attachment; dropped when that attachment has ended meanwhile.
    Stream(u64, Box<FromGateway>),
    Close(GatewayError),
}

fn refused(session: String, why: Refusal) -> FromGateway {
    FromGateway::From { session, message: FromSession::Refused { why } }
}

async fn send(sink: &mut Sink, message: &FromGateway) -> bool {
    let Ok(text) = serde_json::to_string(message) else { return false };
    let sent = tokio::time::timeout(SEND_TIME, sink.send(Message::Text(text.into()))).await;
    matches!(sent, Ok(Ok(())))
}

/// The first message must be `Enter` with a token, in time.
async fn entering(stream: &mut SplitStream<WebSocket>) -> Result<String, GatewayError> {
    let first = tokio::time::timeout(ENTER_TIME, async {
        loop {
            match stream.next().await {
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                other => return other,
            }
        }
    });
    let Ok(Some(Ok(Message::Text(text)))) = first.await else { return Err(GatewayError::NotPaired) };
    if text.len() > MAX_ENTER {
        return Err(GatewayError::BadMessage);
    }
    match serde_json::from_str(&text) {
        Ok(ToGateway::Enter { v: GATEWAY, token }) => Ok(token),
        Ok(ToGateway::Enter { .. }) => Err(GatewayError::OtherVersion),
        _ => Err(GatewayError::BadMessage),
    }
}

pub async fn client(socket: WebSocket, shared: Arc<Shared>, from: IpAddr) {
    let (mut sink, mut stream) = socket.split();
    let entered = entering(&mut stream).await.and_then(|token| {
        // Asked again here: many sockets may have been opened before the first failed.
        if shared.may_try(from) { shared.enter(&token).ok_or(GatewayError::NotPaired) } else { Err(GatewayError::NotPaired) }
    });
    let (who, right) = match entered {
        Ok(entered) => entered,
        Err(why) => {
            shared.failed_try(from);
            send(&mut sink, &FromGateway::Closed { why }).await;
            drop(tokio::time::timeout(SEND_TIME, sink.close()).await);
            return;
        }
    };
    (shared.log)("a client entered");
    let welcome = FromGateway::Welcome { v: GATEWAY, right, computer: shared.computer.clone() };
    if !send(&mut sink, &welcome).await {
        return;
    }
    let (out, queue) = mpsc::channel(OUT_QUEUE);
    let live = Live::default();
    let client = Client {
        shared: shared.clone(),
        who: who.clone(),
        out,
        live: live.clone(),
        attached: HashMap::new(),
        next: 0,
        asked: Arc::new(Semaphore::new(MAX_ASKED)),
    };
    // Whichever ends first ends the connection; the attachments go with it.
    tokio::select! {
        () = write(sink, queue, live, &shared, &who) => {}
        () = client.read(stream) => {}
    }
}

/// Resolves when `who` is not allowed in any more.
async fn removed(shared: &Shared, who: &Who, changed: &mut watch::Receiver<u64>) {
    loop {
        if shared.right_of(who).is_none() {
            return;
        }
        if changed.changed().await.is_err() {
            return;
        }
    }
}

async fn write(mut sink: Sink, mut queue: mpsc::Receiver<Out>, live: Live, shared: &Shared, who: &Who) {
    let mut list = shared.list.clone();
    let mut changed = shared.changed.clone();
    list.mark_changed();
    let gone = removed(shared, who, &mut changed);
    tokio::pin!(gone);
    loop {
        let message = tokio::select! {
            biased;
            () = &mut gone => break,
            Ok(()) = list.changed() => FromGateway::Sessions { sessions: list.borrow_and_update().clone() },
            out = queue.recv() => match out {
                Some(Out::Direct(message)) => *message,
                Some(Out::Stream(generation, message)) => {
                    if !live.lock().unwrap_or_else(PoisonError::into_inner).contains(&generation) {
                        continue;
                    }
                    *message
                }
                Some(Out::Close(why)) => {
                    send(&mut sink, &FromGateway::Closed { why }).await;
                    drop(tokio::time::timeout(SEND_TIME, sink.close()).await);
                    return;
                }
                None => return,
            },
        };
        tokio::select! {
            biased;
            () = &mut gone => break,
            sent = send(&mut sink, &message) => if !sent { return },
        }
    }
    (shared.log)("a removed device was disconnected");
    drop(tokio::time::timeout(Duration::from_secs(1), async {
        send(&mut sink, &FromGateway::Closed { why: GatewayError::NotPaired }).await;
        drop(sink.close().await);
    })
    .await);
}

/// Makes a thread that waits for a session's next message come back. `vatra-host` offers no way to
/// close a connection from outside, but a session ends a client that sends a line which is too long,
/// after handing out what was queued.
fn let_go(sender: &vatra_host::Sender) {
    let text = "x".repeat(vatra_host::MAX_CLIENT_LINE);
    drop(sender.send(&ToSession::Say { text, when: When::Later }));
}

/// A shown session. Dropping it ends both threads; the session goes on.
struct Attached {
    generation: u64,
    to_session: threads::SyncSender<ToSession>,
    ended: Arc<AtomicBool>,
}

struct Follow {
    folder: PathBuf,
    session: String,
    after: Option<u64>,
    generation: u64,
    out: mpsc::Sender<Out>,
    ended: Arc<AtomicBool>,
}

impl Follow {
    fn pass(&self, message: FromSession) -> bool {
        let message = FromGateway::From { session: self.session.clone(), message };
        self.out.blocking_send(Out::Stream(self.generation, Box::new(message))).is_ok()
    }

    /// Runs on its own thread until the session or the attachment ends.
    fn run(self, from_client: threads::Receiver<ToSession>) {
        match vatra_host::connect(&self.folder, &self.session, self.after) {
            Ok(connection) => self.stream(connection, from_client),
            Err(_) => drop(self.pass(FromSession::Refused { why: Refusal::BadMessage })),
        }
        self.ended.store(true, Ordering::Release);
    }

    fn stream(&self, mut connection: vatra_host::Connection, from_client: threads::Receiver<ToSession>) {
        let sender = connection.sender();
        // The connection is told how it was asked, so that the client can tell where it starts.
        let welcome = FromSession::Welcome {
            v: vatra_contracts::session::PROTOCOL,
            info: Box::new(connection.info.clone()),
        };
        let writing = thread::Builder::new().spawn(move || {
            for message in from_client {
                if sender.send(&message).is_err() {
                    break;
                }
            }
            let_go(&sender);
        });
        let Ok(writing) = writing else { return };
        let mut open = self.pass(welcome);
        // Read to the end even when nobody listens, so that the session can close properly.
        while let Ok(Some(message)) = connection.recv() {
            open = open && self.pass(message);
        }
        // The writer ends when the attachment is dropped; it is not waited for.
        drop(writing);
    }
}

struct Client {
    shared: Arc<Shared>,
    who: Who,
    out: mpsc::Sender<Out>,
    live: Live,
    attached: HashMap<String, Attached>,
    next: u64,
    asked: Arc<Semaphore>,
}

/// What a message to a session needs.
fn needed(message: &ToSession) -> Option<Right> {
    match message {
        ToSession::Say { .. }
        | ToSession::Type { .. }
        | ToSession::Resize { .. }
        | ToSession::Rename { .. }
        | ToSession::Stop => Some(Right::Work),
        ToSession::Answer { .. } => Some(Right::Approve),
        // The gateway itself greets the session.
        ToSession::Hello { .. } => None,
    }
}

fn failed(request: u64, code: GatewayError) -> FromGateway {
    FromGateway::Reply { request, reply: Reply::Failed { code, detail: code.to_string() } }
}

impl Client {
    async fn tell(&self, message: FromGateway) {
        drop(self.out.send(Out::Direct(Box::new(message))).await);
    }

    async fn read(mut self, mut stream: SplitStream<WebSocket>) {
        let why = loop {
            let text = match stream.next().await {
                Some(Ok(Message::Text(text))) => text,
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                Some(Ok(Message::Binary(_))) => break GatewayError::BadMessage,
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return,
            };
            let Ok(message) = serde_json::from_str::<ToGateway>(&text) else { break GatewayError::BadMessage };
            // Looked up for every message: a removed or weakened device has no say at once.
            let Some(right) = self.shared.right_of(&self.who) else { break GatewayError::NotPaired };
            self.retain_open();
            if let Err(why) = self.handle(message, right).await {
                break why;
            }
        };
        drop(self.out.send(Out::Close(why)).await);
        // The writer says goodbye and ends the connection.
        std::future::pending::<()>().await;
    }

    async fn handle(&mut self, message: ToGateway, right: Right) -> Result<(), GatewayError> {
        match message {
            ToGateway::Enter { .. } => return Err(GatewayError::BadMessage),
            ToGateway::Attach { session, after } => self.attach(session, after).await,
            ToGateway::Detach { session } => self.detach(&session),
            ToGateway::Send { session, message } => self.pass_on(session, message, right).await,
            ToGateway::Start { request, what, folder, name, worktree } => {
                if right < Right::Work {
                    self.tell(failed(request, GatewayError::NotAllowed)).await;
                } else {
                    self.start(request, what, folder, name, worktree).await;
                }
            }
            ToGateway::Ask { request, query } => self.answer(request, query).await,
        }
        Ok(())
    }

    fn detach(&mut self, session: &str) {
        if let Some(old) = self.attached.remove(session) {
            self.live.lock().unwrap_or_else(PoisonError::into_inner).remove(&old.generation);
        }
    }

    /// Forgets attachments whose session has ended. What they still have queued is still delivered.
    fn retain_open(&mut self) {
        self.attached.retain(|_, attached| !attached.ended.load(Ordering::Acquire));
    }

    async fn attach(&mut self, session: String, after: Option<u64>) {
        self.detach(&session);
        if self.attached.len() >= MAX_ATTACHED {
            return self.tell(refused(session, Refusal::TooMany)).await;
        }
        self.next += 1;
        let generation = self.next;
        let (to_session, from_client) = threads::sync_channel(IN_QUEUE);
        let ended = Arc::new(AtomicBool::new(false));
        let follow = Follow {
            folder: self.shared.sessions.clone(),
            session: session.clone(),
            after,
            generation,
            out: self.out.clone(),
            ended: ended.clone(),
        };
        self.live.lock().unwrap_or_else(PoisonError::into_inner).insert(generation);
        if thread::Builder::new().spawn(move || follow.run(from_client)).is_err() {
            return self.tell(refused(session, Refusal::TooMany)).await;
        }
        self.attached.insert(session, Attached { generation, to_session, ended });
    }

    async fn pass_on(&mut self, session: String, message: ToSession, right: Right) {
        // The contract has no word for "not allowed" here.
        if needed(&message).is_none_or(|needed| right < needed) {
            return self.tell(refused(session, Refusal::BadMessage)).await;
        }
        let sent = match self.attached.get(&session) {
            Some(attached) => attached.to_session.try_send(message),
            None => return self.tell(refused(session, Refusal::BadMessage)).await,
        };
        if sent.is_err() {
            self.tell(refused(session, Refusal::TooSlow)).await;
        }
    }

    /// Runs `work` off the runtime and sends what it returns, without holding up other messages.
    async fn run_apart(
        &self,
        request: u64,
        shared_limit: Option<Arc<Semaphore>>,
        work: impl FnOnce() -> Reply + Send + 'static,
    ) {
        let Ok(mine) = self.asked.clone().try_acquire_owned() else {
            return self.tell(failed(request, GatewayError::Failed)).await;
        };
        let out = self.out.clone();
        tokio::spawn(async move {
            let _ours = match shared_limit {
                Some(limit) => limit.acquire_owned().await.ok(),
                None => None,
            };
            let reply = match tokio::task::spawn_blocking(work).await {
                Ok(reply) => FromGateway::Reply { request, reply },
                Err(_) => failed(request, GatewayError::Failed),
            };
            drop(mine);
            drop(out.send(Out::Direct(Box::new(reply))).await);
        });
    }

    async fn start(&self, request: u64, what: Start, folder: String, name: Option<String>, worktree: bool) {
        let shared = self.shared.clone();
        let work = move || {
            let Some(folder) = files::start_folder(&shared, Path::new(&folder)) else {
                return Reply::Failed { code: GatewayError::BadFolder, detail: GatewayError::BadFolder.to_string() };
            };
            let name = name.map(|name| clean(&name, 60)).filter(|name| !name.is_empty());
            match shared.launcher.start(what, &folder, name.as_deref(), worktree) {
                Ok(session) => Reply::Started { session },
                Err(why) => Reply::Failed { code: GatewayError::Failed, detail: clean(&why, 500) },
            }
        };
        self.run_apart(request, None, work).await;
    }

    async fn answer(&self, request: u64, query: Query) {
        let shared = self.shared.clone();
        let limit = self.shared.questions.clone();
        self.run_apart(request, Some(limit), move || files::answer(&shared, query)).await;
    }
}
