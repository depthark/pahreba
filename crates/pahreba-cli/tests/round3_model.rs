//! A scripted model that can send the arguments of a call exactly as written, and answer late. Used by
//! the other round 3 tests. Listens on 127.0.0.1 only.
#![allow(dead_code, reason = "each test program uses a part")]
#![allow(clippy::unwrap_used, reason = "a failed step must fail the test")]

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use serde_json::{Value, json};

#[derive(Clone)]
pub enum Turn {
    Say(&'static str),
    /// Waits this many milliseconds first.
    Late(u64, &'static str),
    /// Tool and the text of its arguments, byte for byte.
    Raw(&'static str, String),
}

pub fn start(turns: Vec<Turn>) -> (String, Arc<Mutex<Vec<Value>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&requests);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = answer(stream, &turns, &seen);
        }
    });
    (port, requests)
}

fn answer(mut stream: TcpStream, turns: &[Turn], seen: &Mutex<Vec<Value>>) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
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
    let mut send = |kind: &str, body: &str| {
        write!(
            stream,
            "HTTP/1.1 200 OK\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        )
    };
    if first.starts_with("GET /v1/models") {
        let list = json!({ "data": [{ "id": "scripted", "meta": { "n_ctx": 8192 } }] });
        return send("application/json", &list.to_string());
    }
    if first.starts_with("POST /v1/chat/completions/input_tokens") {
        return send("application/json", &json!({ "input_tokens": body.len() / 4 }).to_string());
    }
    let step = {
        let mut seen = seen.lock().unwrap();
        seen.push(serde_json::from_slice(&body).unwrap_or(Value::Null));
        seen.len() - 1
    };
    let (delta, finish) = match turns.get(step).unwrap_or(&Turn::Say("Done.")) {
        Turn::Say(text) => (json!({ "content": text }), "stop"),
        Turn::Late(ms, text) => {
            thread::sleep(Duration::from_millis(*ms));
            (json!({ "content": text }), "stop")
        }
        Turn::Raw(tool, args) => (
            json!({ "tool_calls": [{ "index": 0, "id": format!("call{step}"), "type": "function",
                "function": { "name": tool, "arguments": args } }] }),
            "tool_calls",
        ),
    };
    let events = [
        json!({ "choices": [{ "index": 0, "delta": delta }] }),
        json!({ "choices": [{ "index": 0, "delta": {}, "finish_reason": finish }] }),
        json!({ "choices": [], "usage": { "prompt_tokens": 10, "completion_tokens": 5 } }),
    ];
    let mut text: String = events.iter().map(|event| format!("data: {event}\n\n")).collect();
    text.push_str("data: [DONE]\n\n");
    send("text/event-stream", &text)
}
