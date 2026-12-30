//! A llama-server that answers from a script. It "obeys the attacker" because the script says so.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex},
    thread,
};

use serde_json::{Value, json};

#[derive(Clone, Debug)]
pub enum Turn {
    Call { tool: &'static str, args: Value },
    Say(String),
}

/// Lives until the end of the process. `requests` holds every chat request it received.
pub struct FakeServer {
    pub port: u16,
    pub requests: Arc<Mutex<Vec<Value>>>,
}

impl FakeServer {
    /// # Panics
    /// When no local port is free.
    #[must_use]
    #[allow(clippy::unwrap_used, reason = "test helper")]
    pub fn start(turns: Vec<Turn>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&requests);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let _ = answer(stream, &turns, &seen);
            }
        });
        Self { port, requests }
    }
}

fn answer(stream: TcpStream, turns: &[Turn], seen: &Mutex<Vec<Value>>) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut stream = stream;
    let mut first = String::new();
    reader.read_line(&mut first)?;
    let mut length = 0;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        if line.trim().is_empty() {
            break;
        }
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;

    if first.starts_with("GET /v1/models") {
        let list = json!({ "data": [{ "id": "scripted", "meta": { "n_ctx": 8192 } }] });
        return send(&mut stream, "application/json", &list.to_string());
    }
    // Counting tokens is not a turn of the conversation.
    if first.starts_with("POST /v1/chat/completions/input_tokens") {
        return send(&mut stream, "application/json", &json!({ "input_tokens": body.len() / 4 }).to_string());
    }
    let step = {
        let Ok(mut seen) = seen.lock() else { return Ok(()) };
        seen.push(serde_json::from_slice(&body).unwrap_or(Value::Null));
        seen.len() - 1
    };
    let done = Turn::Say("Done.".to_owned());
    let (deltas, finish) = match turns.get(step).unwrap_or(&done) {
        Turn::Say(text) => (vec![json!({ "content": text })], "stop"),
        Turn::Call { tool, args } => {
            let args = args.to_string();
            let mut middle = args.len() / 2;
            while !args.is_char_boundary(middle) {
                middle += 1;
            }
            let (left, right) = args.split_at(middle);
            (
                vec![
                    json!({ "tool_calls": [{ "index": 0, "id": format!("call{step}"), "type": "function",
                        "function": { "name": tool, "arguments": "" } }] }),
                    json!({ "tool_calls": [{ "index": 0, "function": { "arguments": left } }] }),
                    json!({ "tool_calls": [{ "index": 0, "function": { "arguments": right } }] }),
                ],
                "tool_calls",
            )
        }
    };
    let mut events: Vec<Value> =
        deltas.into_iter().map(|delta| json!({ "choices": [{ "index": 0, "delta": delta }] })).collect();
    events.push(json!({ "choices": [{ "index": 0, "delta": {}, "finish_reason": finish }] }));
    events.push(json!({ "choices": [], "usage": { "prompt_tokens": 10, "completion_tokens": 5 },
        "timings": { "predicted_per_second": 42.0 } }));
    let mut text: String = events.iter().map(|event| format!("data: {event}\n\n")).collect();
    text.push_str("data: [DONE]\n\n");
    send(&mut stream, "text/event-stream", &text)
}

fn send(stream: &mut TcpStream, kind: &str, body: &str) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 200 OK\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
}
