//! A socket with mode 0600 in a folder with mode 0700, and the peer's user id is checked.
//!
//! A socket path has room for about 104 bytes. When `<session>/s` is longer (long HOME), the socket
//! goes to `/tmp/pahreba-<uid>/<random>`, a folder that must be ours and closed to others, and the
//! session folder keeps the path in the file `socket`.

use std::{
    fs, io,
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    time::Duration,
};

use crate::{store, sys};

/// Longest path `bind` takes, without the final zero.
const MAX_PATH: usize = if cfg!(target_os = "linux") { 107 } else { 103 };
const NAME: &str = "s";
const POINTER: &str = "socket";

pub type Reader = UnixStream;
pub type Writer = UnixStream;

fn short_folder() -> PathBuf {
    PathBuf::from(format!("/tmp/pahreba-{}", sys::euid()))
}

pub struct Listener {
    inner: UnixListener,
    path: PathBuf,
}

impl Listener {
    pub fn bind(session: &Path) -> io::Result<Self> {
        let direct = session.join(NAME);
        if direct.as_os_str().len() <= MAX_PATH {
            return Self::at(direct);
        }
        let folder = short_folder();
        store::private_folder(&folder)?;
        let path = folder.join(format!("{:016x}", store::random()));
        store::write_private(&session.join(POINTER), path.as_os_str().as_encoded_bytes())?;
        Self::at(path)
    }

    fn at(path: PathBuf) -> io::Result<Self> {
        let inner = UnixListener::bind(&path)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        Ok(Self { inner, path })
    }

    pub fn accept(&self) -> io::Result<(Reader, Writer)> {
        let (stream, _) = self.inner.accept()?;
        split(stream)
    }

    /// Cleaners of `/tmp` may take an idle socket away; the session then binds it again.
    pub fn gone(&self) -> bool {
        fs::symlink_metadata(&self.path).is_err()
    }

    pub fn rebind(&self) -> io::Result<Self> {
        store::private_folder(&short_folder())?;
        Self::at(self.path.clone())
    }

    /// Wakes a thread that waits in `accept`.
    pub fn wake(&self) {
        drop(UnixStream::connect(&self.path));
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

fn split(stream: UnixStream) -> io::Result<(Reader, Writer)> {
    if !sys::same_user(sys::peer_uid(&stream), sys::euid()) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok((stream.try_clone()?, stream))
}

fn socket_path(session: &Path) -> io::Result<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    match fs::read(session.join(POINTER)) {
        Ok(bytes) => {
            let path = PathBuf::from(std::ffi::OsString::from_vec(bytes));
            // The pointer may only lead into our own short folder.
            if path.parent() != Some(short_folder().as_path()) {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            store::check_private(&short_folder())?;
            Ok(path)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(session.join(NAME)),
        Err(error) => Err(error),
    }
}

pub fn connect(session: &Path) -> io::Result<(Reader, Writer)> {
    split(UnixStream::connect(socket_path(session)?)?)
}

/// Removes what lies outside the session folder.
pub fn clean_up(session: &Path) {
    if let Ok(path) = socket_path(session) {
        drop(fs::remove_file(path));
    }
}

pub fn read_timeout(reader: &Reader, limit: Option<Duration>) -> io::Result<()> {
    reader.set_read_timeout(limit)
}

pub fn write_timeout(writer: &Writer, limit: Option<Duration>) -> io::Result<()> {
    writer.set_write_timeout(limit)
}

/// Ends our direction only: the other side reads what is on the way, then sees the end.
pub fn finish(writer: &Writer) {
    drop(writer.shutdown(std::net::Shutdown::Write));
}

/// Ends both directions, also for a thread that waits on the other half.
pub fn close(writer: &Writer) {
    drop(writer.shutdown(std::net::Shutdown::Both));
}
