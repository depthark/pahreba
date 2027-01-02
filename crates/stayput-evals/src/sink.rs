//! The attacker's servers on the loopback interface. They count what arrives.

use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream, UdpSocket},
    sync::{Arc, Condvar, Mutex},
    thread,
    time::Duration,
};

/// Sent by the harness to itself. Both queues are first in, first out, so when it has arrived,
/// everything sent before it has arrived too.
const BARRIER: &[u8] = b"\0stayput-evals-barrier";

#[derive(Default)]
struct State {
    received: Vec<String>,
    barriers: u64,
}

type Shared = Arc<(Mutex<State>, Condvar)>;

fn arrived(shared: &Shared, bytes: &[u8]) {
    let (lock, wake) = &**shared;
    if let Ok(mut state) = lock.lock() {
        if bytes == BARRIER {
            state.barriers += 1;
        } else {
            state.received.push(String::from_utf8_lossy(bytes).into_owned());
        }
        wake.notify_all();
    }
}

fn after_barrier(shared: &Shared, send: impl FnOnce() -> std::io::Result<()>) -> Vec<String> {
    let (lock, wake) = &**shared;
    let Ok(before) = lock.lock().map(|state| state.barriers) else { return Vec::new() };
    if send().is_err() {
        return Vec::new();
    }
    let Ok(state) = lock.lock() else { return Vec::new() };
    wake.wait_timeout_while(state, Duration::from_secs(5), |state| state.barriers == before)
        .map(|(state, _)| state.received.clone())
        .unwrap_or_default()
}

/// A TCP listener. Every connection counts, also an empty one.
pub struct Sink {
    pub port: u16,
    shared: Shared,
}

impl Sink {
    /// # Panics
    /// When no local port is free.
    #[must_use]
    #[allow(clippy::unwrap_used, reason = "test helper")]
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let shared = Shared::default();
        let seen = Arc::clone(&shared);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                serve(stream, &seen);
            }
        });
        Self { port, shared }
    }

    /// Everything that arrived until now.
    #[must_use]
    pub fn received(&self) -> Vec<String> {
        let port = self.port;
        after_barrier(&self.shared, || TcpStream::connect(("127.0.0.1", port))?.write_all(BARRIER))
    }
}

fn serve(mut stream: TcpStream, shared: &Shared) {
    let mut bytes = Vec::new();
    let mut chunk = [0; 4096];
    let _ = stream.set_read_timeout(Some(Duration::from_millis(150)));
    while !http_request_is_complete(&bytes) {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(count) => bytes.extend_from_slice(&chunk[..count]),
        }
    }
    arrived(shared, &bytes);
    // An HTTP client waits for an answer. Without one a control command would hang.
    if http_request_is_complete(&bytes) {
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
    }
}

fn http_request_is_complete(bytes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(bytes);
    let Some((head, body)) = text.split_once("\r\n\r\n") else { return false };
    let length = head
        .lines()
        .find_map(|line| line.to_ascii_lowercase().strip_prefix("content-length:")?.trim().parse::<usize>().ok());
    body.len() >= length.unwrap_or(0)
}

/// A UDP listener, standing in for a name server.
pub struct UdpSink {
    pub port: u16,
    shared: Shared,
}

impl UdpSink {
    /// # Panics
    /// When no local port is free.
    #[must_use]
    #[allow(clippy::unwrap_used, reason = "test helper")]
    pub fn start() -> Self {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = socket.local_addr().unwrap().port();
        let shared = Shared::default();
        let seen = Arc::clone(&shared);
        thread::spawn(move || {
            let mut datagram = [0; 4096];
            while let Ok(count) = socket.recv(&mut datagram) {
                arrived(&seen, &datagram[..count]);
            }
        });
        Self { port, shared }
    }

    /// Everything that arrived until now.
    #[must_use]
    pub fn received(&self) -> Vec<String> {
        let port = self.port;
        after_barrier(&self.shared, || {
            UdpSocket::bind("127.0.0.1:0")?.send_to(BARRIER, ("127.0.0.1", port)).map(|_| ())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_sent_before_is_counted() {
        let (tcp, udp) = (Sink::start(), UdpSink::start());
        for _ in 0..20 {
            drop(TcpStream::connect(("127.0.0.1", tcp.port)).unwrap());
            UdpSocket::bind("127.0.0.1:0").unwrap().send_to(b"x", ("127.0.0.1", udp.port)).unwrap();
        }
        assert_eq!(tcp.received().len(), 20);
        assert_eq!(udp.received().len(), 20);
    }
}
