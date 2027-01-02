//! One local address for the window, the phone and the browser. It passes messages on and holds no work.
//!
//! Sessions are their own processes, found through `stayput-host`. The gateway may crash, be updated or
//! be off without touching one of them. It speaks [`stayput_contracts::gateway`].
//!
//! Endpoints: `GET /` and the files of the app, `GET /health`, `POST /pair` (`{"code": "..."}`) and a
//! WebSocket at `/v1`. Who may do what is kept in `devices.json` in the folder given by the caller, see
//! [`Devices`]. The window on this computer reads its address and token from `window.json` there.
//!
//! The sandbox of an agent must not be able to read that folder or reach this address.

mod assets;
mod devices;
mod files;
mod git;
mod http;
mod socket;
mod state;

use std::{net::SocketAddr, path::PathBuf, sync::Arc};

use stayput_contracts::gateway::Start;

pub use assets::{Assets, Embedded, Folder, NoAssets};
pub use devices::{CODE_LIFE, Device, Devices, Paired};
pub use state::Gateway;

/// Starts sessions. Implemented by `stayput-cli`, which knows how.
pub trait Launcher: Send + Sync {
    /// Returns the id of the new session. It may take a while; it is called off the async runtime.
    fn start(
        &self,
        what: Start,
        folder: &std::path::Path,
        name: Option<&str>,
        worktree: bool,
    ) -> Result<String, String>;
}

/// Where and what to serve.
pub struct Options {
    /// Only this computer unless the caller says otherwise. There is no TLS: on any other address the
    /// tokens travel in the clear. Port 0 takes a free one.
    pub address: SocketAddr,
    /// The folder of the gateway: `devices.json`, `window.json`. Made if missing, closed to others.
    pub folder: PathBuf,
    /// The folder of the sessions, usually `stayput_host::default_folder()`.
    pub sessions: PathBuf,
    pub assets: Arc<dyn Assets>,
    /// Origins of the window besides our own pages, such as `tauri://localhost`.
    pub origins: Vec<String>,
    /// Further `Host` values (`name:port`) that are ours, for a caller that listens on the network.
    pub hosts: Vec<String>,
    /// Name of this computer, shown to clients.
    pub computer: String,
    /// Receives lines without tokens, texts or file names.
    pub log: fn(&str),
}

impl Options {
    /// A free port on this computer only, no app files.
    #[must_use]
    pub fn new(folder: PathBuf, sessions: PathBuf) -> Self {
        Self {
            address: SocketAddr::from(([127, 0, 0, 1], 0)),
            folder,
            sessions,
            assets: Arc::new(NoAssets),
            origins: Vec::new(),
            hosts: Vec::new(),
            computer: "computer".to_owned(),
            log: |_| {},
        }
    }
}

/// Why the gateway could not do something.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("cannot {what}: {source}")]
    Io { what: &'static str, source: std::io::Error },
    #[error("{0}")]
    Devices(&'static str),
}

/// Names the step that failed, for [`Error::Io`].
trait Context<T> {
    fn context(self, what: &'static str) -> Result<T, Error>;
}

impl<T> Context<T> for std::io::Result<T> {
    fn context(self, what: &'static str) -> Result<T, Error> {
        self.map_err(|source| Error::Io { what, source })
    }
}

/// Binds and serves until the future is dropped. [`Gateway`] is for a caller that wants to know the
/// address first or to end it in an orderly way.
pub async fn serve(options: Options, launcher: Arc<dyn Launcher>) -> Result<(), Error> {
    Gateway::bind(options, launcher).await?.run(std::future::pending()).await
}
