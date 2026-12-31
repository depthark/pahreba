//! What all connections share, and the running gateway.

use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use pahreba_contracts::{SessionInfo, gateway::Right};
use tokio::{
    net::TcpListener,
    sync::{Semaphore, watch},
};

use crate::{
    Assets, Context, Devices, Error, Launcher, Options,
    devices::{digest, private_folder, same, secret, write_private},
    http,
};

const WINDOW_FILE: &str = "window.json";
/// How often the sessions and the device list are looked at.
const LOOK: Duration = Duration::from_millis(200);
/// Wrong tokens or codes from one address before it has to wait.
const TRIES: usize = 10;
const TRIES_WINDOW: Duration = Duration::from_secs(60);
const MAX_CONNECTIONS: usize = 64;
/// Questions about files that run at the same time; each may hold some megabytes.
const MAX_QUESTIONS: usize = 4;

/// Who a connection is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Who {
    /// The window on this computer.
    Window,
    Device(String),
}

pub struct Shared {
    pub sessions: PathBuf,
    /// The gateway's own folder: never shown to a client.
    pub folder: PathBuf,
    pub devices: Devices,
    window_digest: String,
    pub launcher: Arc<dyn Launcher>,
    pub assets: Arc<dyn Assets>,
    pub hosts: Vec<String>,
    pub origins: Vec<String>,
    pub computer: String,
    pub log: fn(&str),
    attempts: Mutex<HashMap<IpAddr, Vec<Instant>>>,
    pub connections: Arc<Semaphore>,
    pub questions: Arc<Semaphore>,
    /// The list of sessions as last seen.
    pub list: watch::Receiver<Vec<SessionInfo>>,
    /// Grows when the device list changes.
    pub changed: watch::Receiver<u64>,
    stopping: AtomicBool,
}

impl Shared {
    /// The device or window that owns this token, and what it may do.
    pub fn enter(&self, token: &str) -> Option<(Who, Right)> {
        let token = digest(token);
        if same(&token, &self.window_digest) {
            return Some((Who::Window, Right::Approve));
        }
        let device = self.devices.enter(&token)?;
        Some((Who::Device(device.id), device.right))
    }

    /// What `who` may still do. `None` when it was removed or the list cannot be read.
    pub fn right_of(&self, who: &Who) -> Option<Right> {
        match who {
            Who::Window => Some(Right::Approve),
            Who::Device(id) => self.devices.list().ok()?.into_iter().find(|d| d.id == *id).map(|d| d.right),
        }
    }

    fn recent(map: &mut HashMap<IpAddr, Vec<Instant>>) {
        map.retain(|_, times| {
            times.retain(|at| at.elapsed() < TRIES_WINDOW);
            !times.is_empty()
        });
    }

    /// May this address try a token or a code?
    pub fn may_try(&self, from: IpAddr) -> bool {
        let mut attempts = self.attempts.lock().unwrap_or_else(PoisonError::into_inner);
        Self::recent(&mut attempts);
        attempts.get(&from).is_none_or(|times| times.len() < TRIES)
    }

    pub fn failed_try(&self, from: IpAddr) {
        let mut attempts = self.attempts.lock().unwrap_or_else(PoisonError::into_inner);
        attempts.entry(from).or_default().push(Instant::now());
        (self.log)("refused: a wrong or late token or code");
    }
}

/// Looks for changes of the sessions and the device list until the gateway is gone.
fn watch_folders(shared: Arc<Shared>, list: watch::Sender<Vec<SessionInfo>>, changed: watch::Sender<u64>) {
    let mut watcher = pahreba_host::watch(&shared.sessions);
    let mut stamp = shared.devices.stamp();
    while !shared.stopping.load(Ordering::Acquire) {
        if let Ok(Some(now)) = watcher.next(Duration::ZERO) {
            list.send_if_modified(|old| {
                let differs = *old != now;
                *old = now;
                differs
            });
        }
        let now = shared.devices.stamp();
        if now != stamp {
            stamp = now;
            changed.send_modify(|n| *n += 1);
        }
        thread::sleep(LOOK);
    }
}

/// Ends the watching thread when the gateway is dropped.
struct Stop(Arc<Shared>);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.stopping.store(true, Ordering::Release);
    }
}

/// A gateway that listens and has not begun to answer yet.
pub struct Gateway {
    listener: TcpListener,
    address: SocketAddr,
    shared: Arc<Shared>,
    stop: Stop,
}

/// Our names in a `Host` header for the address we listen on.
fn own_hosts(address: SocketAddr) -> Vec<String> {
    let port = address.port();
    let mut hosts = Vec::new();
    let ip = address.ip();
    if ip.is_loopback() || ip.is_unspecified() {
        hosts.push(format!("localhost:{port}"));
        hosts.push(if ip.is_ipv6() { format!("[::1]:{port}") } else { format!("127.0.0.1:{port}") });
    }
    if !ip.is_unspecified() {
        hosts.push(address.to_string());
    }
    hosts.dedup();
    hosts
}

/// Scratch repositories of a gateway that was killed while it answered.
fn remove_leftovers(folder: &Path) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for entry in entries.filter_map(Result::ok) {
        if entry.file_name().to_string_lossy().starts_with("git-") {
            drop(std::fs::remove_dir_all(entry.path()));
        }
    }
}

impl Gateway {
    /// Takes the port, makes the folder and writes a new token for the window.
    pub async fn bind(options: Options, launcher: Arc<dyn Launcher>) -> Result<Self, Error> {
        private_folder(&options.folder).context("make the folder of the gateway")?;
        let devices = Devices::open(&options.folder)?;
        remove_leftovers(&options.folder);
        let listener = TcpListener::bind(options.address).await.context("listen on the address")?;
        let address = listener.local_addr().context("listen on the address")?;
        let token = secret(32)?;
        let window = serde_json::json!({ "address": address.to_string(), "token": token });
        write_private(&options.folder.join(WINDOW_FILE), window.to_string().as_bytes())
            .context("write the token of the window")?;

        let mut hosts = own_hosts(address);
        hosts.extend(options.hosts.iter().map(|h| h.to_ascii_lowercase()));
        let mut origins: Vec<String> = hosts.iter().map(|host| format!("http://{host}")).collect();
        origins.extend(options.origins);

        let (list_in, list) = watch::channel(pahreba_host::list(&options.sessions).unwrap_or_default());
        let (changed_in, changed) = watch::channel(0);
        let shared = Arc::new(Shared {
            sessions: options.sessions,
            folder: options.folder,
            devices,
            window_digest: digest(&token),
            launcher,
            assets: options.assets,
            hosts,
            origins,
            computer: options.computer,
            log: options.log,
            attempts: Mutex::default(),
            connections: Arc::new(Semaphore::new(MAX_CONNECTIONS)),
            questions: Arc::new(Semaphore::new(MAX_QUESTIONS)),
            list,
            changed,
            stopping: AtomicBool::new(false),
        });
        let watching = shared.clone();
        thread::Builder::new().spawn(move || watch_folders(watching, list_in, changed_in)).context("start a thread")?;
        let stop = Stop(shared.clone());
        Ok(Self { listener, address, shared, stop })
    }

    #[must_use]
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Answers until `until` is done. Open connections end with the gateway.
    pub async fn run(self, until: impl Future<Output = ()> + Send + 'static) -> Result<(), Error> {
        let Self { listener, shared, stop, .. } = self;
        (shared.log)("the gateway answers");
        let app = http::router(shared.clone()).into_make_service_with_connect_info::<SocketAddr>();
        let served = axum::serve(listener, app).with_graceful_shutdown(until).await;
        drop(stop);
        // A newer gateway may have written its own by now.
        let file = shared.folder.join(WINDOW_FILE);
        let window: Option<serde_json::Value> =
            std::fs::read(&file).ok().and_then(|text| serde_json::from_slice(&text).ok());
        let token = window.as_ref().and_then(|window| window.get("token")?.as_str());
        if token.is_some_and(|token| digest(token) == shared.window_digest) {
            drop(std::fs::remove_file(file));
        }
        served.context("serve")
    }
}
