//! Sessions that go on when nobody watches: process, history, socket and client.
//!
//! Every session is one process (decision 0013). It owns a folder `<sessions>/<id>/` with
//! `info.json`, `events.jsonl`, a lock it holds as long as it lives, and a local socket. Inside that
//! process [`serve`] runs a [`stayput_contracts::Body`]; everybody else uses [`start`], [`list`] and
//! [`connect`].
//!
//! Names, titles and event texts were written by programs or models: they are foreign text and go
//! through `safe()` before they are printed.

mod client;
mod history;
mod hub;
mod net;
mod outbox;
mod server;
mod store;
#[cfg(unix)]
mod sys;
#[cfg(windows)]
mod sys_windows;

pub use client::{Connection, Sender, Watcher, connect, detach, find, remove, start, start_again, watch};
pub use history::{Saved, saved};
pub use server::{Options, create_over, serve, serve_again};
pub use store::{default_folder, list, new_id, private_folder, write_private};

/// Longest line a client may send to a session.
pub const MAX_CLIENT_LINE: usize = 1024 * 1024;
/// Clients a session serves at the same time.
pub const MAX_CLIENTS: usize = 32;

/// Why something with a session did not work. Names in it are foreign text.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("cannot {what}: {source}")]
    Io { what: &'static str, source: std::io::Error },
    #[error("there is no home folder; set HOME")]
    NoHome,
    #[error("a session id has only letters, digits, - and _, at most 64")]
    BadId,
    #[error("there is no session {0}; see the list of sessions")]
    NoSession(String),
    #[error("more than one session starts with {0}; type more of the id")]
    Ambiguous(String),
    #[error("a session with id {0} exists already")]
    Exists(String),
    #[error("the session is still running; stop it first")]
    StillRunning,
    #[error("the session is not running any more")]
    NotRunning,
    #[error("the session refused: {0}")]
    Refused(stayput_contracts::session::Refusal),
    #[error("the session did not start: {0}")]
    Start(String),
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
