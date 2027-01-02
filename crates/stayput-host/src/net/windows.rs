//! A named pipe that only its owner may open. UNVERIFIED: written without a Windows computer.
//!
//! The pipe has a random name that the session folder keeps in the file `socket`. Remote clients are
//! rejected by the default of `interprocess`. There are no timeouts and no shutdown on pipes, so a
//! client that reads nothing keeps its thread until it goes away.

use std::{
    io::{self, Read, Write},
    path::Path,
    sync::Arc,
    time::Duration,
};

use interprocess::{
    local_socket::{GenericNamespaced, ListenerOptions, Stream, prelude::*},
    os::windows::{ToWtf16, local_socket::ListenerOptionsExt, security_descriptor::SecurityDescriptor},
};

use crate::store;

const POINTER: &str = "socket";
/// Protected list with one entry: the owner of the pipe may do everything, nobody else anything.
const OWNER_ONLY: &str = "D:P(A;;GA;;;OW)";

/// Both directions use the one stream; pipes of `interprocess` allow that from two threads.
pub struct Half(Arc<Stream>);
pub type Reader = Half;
pub type Writer = Half;

impl Read for Half {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        (&*self.0).read(buffer)
    }
}

impl Write for Half {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        (&*self.0).write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        (&*self.0).flush()
    }
}

fn halves(stream: Stream) -> (Reader, Writer) {
    let stream = Arc::new(stream);
    (Half(stream.clone()), Half(stream))
}

pub struct Listener {
    inner: interprocess::local_socket::Listener,
    name: String,
}

impl Listener {
    pub fn bind(session: &Path) -> io::Result<Self> {
        let name = format!("stayput-{:016x}{:016x}", store::random(), store::random());
        let sddl = OWNER_ONLY.to_wtf_16().map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        let inner = ListenerOptions::new()
            .name(name.as_str().to_ns_name::<GenericNamespaced>()?)
            .security_descriptor(SecurityDescriptor::deserialize(&sddl)?)
            .create_sync()?;
        store::write_private(&session.join(POINTER), name.as_bytes())?;
        Ok(Self { inner, name })
    }

    pub fn accept(&self) -> io::Result<(Reader, Writer)> {
        Ok(halves(self.inner.accept()?))
    }

    pub fn gone(&self) -> bool {
        false
    }

    pub fn rebind(&self) -> io::Result<Self> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub fn wake(&self) {
        if let Ok(name) = self.name.as_str().to_ns_name::<GenericNamespaced>() {
            drop(Stream::connect(name));
        }
    }

    pub fn path(&self) -> &Path {
        Path::new(&self.name)
    }
}

pub fn connect(session: &Path) -> io::Result<(Reader, Writer)> {
    let name = std::fs::read_to_string(session.join(POINTER))?;
    Ok(halves(Stream::connect(name.as_str().to_ns_name::<GenericNamespaced>()?)?))
}

pub fn clean_up(_session: &Path) {}

pub fn read_timeout(_reader: &Reader, _limit: Option<Duration>) -> io::Result<()> {
    Ok(())
}

pub fn write_timeout(_writer: &Writer, _limit: Option<Duration>) -> io::Result<()> {
    Ok(())
}

pub fn finish(_writer: &Writer) {}

pub fn close(_writer: &Writer) {}
