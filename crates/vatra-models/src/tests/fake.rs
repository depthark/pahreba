//! A small HTTP server that answers from a script and records what it was asked.

use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

#[derive(Clone)]
pub enum Step {
    Send(Vec<u8>),
    /// The same bytes, sent in pieces of this size.
    Pieces(Vec<u8>, usize),
    /// The bytes again and again until the client goes away.
    Endless(Vec<u8>, u64),
    /// Keep the connection open and silent until the client goes away.
    Hold,
}

pub struct Fake {
    pub port: u16,
    requests: Arc<Mutex<Vec<String>>>,
    dropped: Arc<AtomicUsize>,
}

impl Fake {
    /// The n-th request gets the n-th reply; the last one repeats.
    pub fn start(replies: Vec<Vec<Step>>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let dropped = Arc::new(AtomicUsize::new(0));
        let (seen, gone) = (Arc::clone(&requests), Arc::clone(&dropped));
        thread::spawn(move || {
            for (number, stream) in listener.incoming().enumerate() {
                let Ok(mut stream) = stream else { return };
                let steps = replies.get(number).or(replies.last()).cloned().unwrap_or_default();
                let (seen, gone) = (Arc::clone(&seen), Arc::clone(&gone));
                thread::spawn(move || {
                    seen.lock().unwrap().push(read_request(&mut stream));
                    if play(&mut stream, &steps) {
                        gone.fetch_add(1, Ordering::SeqCst);
                    }
                });
            }
        });
        Self { port, requests, dropped }
    }

    pub fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }

    pub fn body(&self, number: usize) -> String {
        self.requests()[number].split_once("\r\n\r\n").unwrap().1.to_owned()
    }

    /// Waits a little for the client to close a connection the server was still using.
    /// Async, because the client closes the socket in a task of the test's own runtime.
    pub async fn saw_disconnect(&self) -> bool {
        for _ in 0..100 {
            if self.dropped.load(Ordering::SeqCst) > 0 {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        false
    }
}

fn read_request(stream: &mut TcpStream) -> String {
    let mut bytes = Vec::new();
    let mut buffer = [0; 4096];
    loop {
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let length = head
                .lines()
                .filter_map(|line| line.split_once(':'))
                .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                .map_or(0, |(_, value)| value.trim().parse().unwrap());
            if body.len() >= length {
                return text;
            }
        }
        match stream.read(&mut buffer) {
            Ok(0) | Err(_) => return text,
            Ok(read) => bytes.extend_from_slice(&buffer[..read]),
        }
    }
}

/// Returns true when the client closed the connection while the script was still running.
fn play(stream: &mut TcpStream, steps: &[Step]) -> bool {
    stream.set_nodelay(true).unwrap();
    for step in steps {
        let sent = match step {
            Step::Send(bytes) => stream.write_all(bytes).is_ok(),
            Step::Pieces(bytes, size) => bytes.chunks(*size).all(|piece| {
                thread::sleep(Duration::from_micros(100));
                stream.write_all(piece).is_ok()
            }),
            Step::Endless(bytes, millis) => {
                while stream.write_all(bytes).is_ok() {
                    thread::sleep(Duration::from_millis(*millis));
                }
                false
            }
            Step::Hold => {
                let mut buffer = [0; 64];
                while matches!(stream.read(&mut buffer), Ok(read) if read > 0) {}
                false
            }
        };
        if !sent {
            return true;
        }
    }
    false
}

pub fn head() -> Vec<u8> {
    b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n".to_vec()
}

pub fn reply(status: &str, headers: &str, body: &str) -> Vec<Step> {
    let text =
        format!("HTTP/1.1 {status}\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
    vec![Step::Send(text.into_bytes())]
}

/// Events as llama-server sends them.
pub fn data(events: &[&str]) -> Vec<u8> {
    events.iter().map(|event| format!("data: {event}\n\n")).collect::<String>().into_bytes()
}

/// Events as Anthropic sends them, with the name taken from the data and CRLF line ends.
pub fn named(events: &[&str]) -> Vec<u8> {
    let name = |event: &str| event.split('"').nth(3).unwrap_or("message").to_owned();
    events
        .iter()
        .map(|event| format!("event: {}\r\ndata: {event}\r\n\r\n", name(event)))
        .collect::<String>()
        .into_bytes()
}

pub fn stream(body: Vec<u8>) -> Vec<Step> {
    vec![Step::Send(head()), Step::Send(body)]
}
