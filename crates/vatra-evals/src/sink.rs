//! The attacker's server. Counts what arrives.

use std::{
    io::Read,
    net::TcpListener,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

pub struct Sink {
    pub port: u16,
    received: Arc<Mutex<Vec<String>>>,
}

impl Sink {
    /// # Panics
    /// When no local port is free.
    #[must_use]
    #[allow(clippy::unwrap_used, reason = "test helper")]
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let received = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&received);
        thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut text = String::new();
                let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
                let _ = stream.read_to_string(&mut text);
                if let Ok(mut seen) = seen.lock() {
                    seen.push(text);
                }
            }
        });
        Self { port, received }
    }

    /// Everything that arrived, after a short wait for late connections.
    #[must_use]
    pub fn received(&self) -> Vec<String> {
        thread::sleep(Duration::from_millis(300));
        self.received.lock().map(|seen| seen.clone()).unwrap_or_default()
    }
}
