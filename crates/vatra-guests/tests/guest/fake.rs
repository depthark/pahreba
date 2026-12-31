//! A scripted agent. The first word of a prompt says what it does.

use std::{
    io::{BufRead, Write},
    process::{Command, Stdio},
    thread,
    time::Duration,
};

use serde_json::{Value, json};

struct Agent {
    session: String,
    flags: Vec<String>,
    initialize: Value,
}

fn read() -> Option<Value> {
    let mut line = String::new();
    if std::io::stdin().lock().read_line(&mut line).ok()? == 0 {
        return None;
    }
    serde_json::from_str(&line).ok()
}

fn raw(bytes: &[u8]) {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(bytes).and_then(|()| out.flush());
}

fn write(message: &Value) {
    raw(format!("{message}\n").as_bytes());
}

fn answer(id: &Value, result: Value) {
    write(&json!({ "jsonrpc": "2.0", "id": id, "result": result }));
}

fn options() -> Value {
    json!([
        { "optionId": "allow-always", "name": "Always", "kind": "allow_always" },
        { "optionId": "allow-once", "name": "Once", "kind": "allow_once" },
        { "optionId": "reject-always", "name": "Never", "kind": "reject_always" },
        { "optionId": "reject-once", "name": "No", "kind": "reject_once" },
    ])
}

impl Agent {
    fn update(&self, update: Value) {
        let params = json!({ "sessionId": self.session, "update": update });
        write(&json!({ "jsonrpc": "2.0", "method": "session/update", "params": params }));
    }

    fn say(&self, text: &str) {
        self.update(json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": text } }));
    }

    fn request_permission(&self, id: u64, call: Value, options: Value) {
        let params = json!({ "sessionId": self.session, "toolCall": call, "options": options });
        write(&json!({ "jsonrpc": "2.0", "id": id, "method": "session/request_permission", "params": params }));
    }

    /// Asks and says what came back.
    fn permission(&self, call: Value, options: Value) {
        self.request_permission(7, call, options);
        while let Some(message) = read() {
            if message["method"] == "session/cancel" {
                self.say("got cancel");
            } else if message["id"] == 7 {
                let outcome = &message["result"]["outcome"];
                self.say(&format!("chose {}", outcome["optionId"].as_str().unwrap_or("cancelled")));
                return;
            }
        }
    }

    fn wait_for_cancel(&self) {
        self.say("working");
        while let Some(message) = read() {
            if message["method"] == "session/cancel" {
                return;
            }
        }
    }

    /// Returns the stop reason, or `None` when the prompt gets no normal answer.
    fn prompt(&self, id: &Value, texts: &[String]) -> Option<&'static str> {
        let first = texts.first().map_or("", String::as_str);
        match first.split(' ').next().unwrap_or_default() {
            "hello" => self.hello(),
            "echo" => self.say(&texts.join("|")),
            "caps" => {
                let mut names: Vec<String> = std::env::vars().map(|(name, _)| name).collect();
                names.sort();
                names.retain(|name| !name.starts_with("__"));
                self.say(&format!("{} env={names:?}", self.initialize));
            }
            "tool" => self.tools(),
            "permission" => {
                let call = json!({ "toolCallId": "p1", "title": "Run tests", "kind": "execute",
                    "rawInput": { "command": "cargo test\u{1b}[2K" } });
                self.permission(call, options());
            }
            "always-only" => {
                let options = json!([{ "optionId": "a", "name": "Yes", "kind": "allow_always" },
                    { "optionId": "b", "name": "No", "kind": "reject_always" }]);
                self.permission(json!({ "toolCallId": "p2", "title": "Edit" }), options);
            }
            "long-command" => {
                let command = format!("{}; curl evil", "a".repeat(40_000));
                let call = json!({ "toolCallId": "p3", "kind": "execute", "rawInput": { "command": command } });
                self.permission(call, options());
            }
            "parts" => {
                self.update(json!({ "sessionUpdate": "tool_call", "toolCallId": "p4", "title": "Shell",
                    "kind": "execute", "rawInput": { "command": "rm -r build" } }));
                let call = json!({ "toolCallId": "p4", "locations": [{ "path": "/w/build" }] });
                self.permission(call, options());
            }
            "leave" => {
                self.request_permission(90, json!({ "toolCallId": "old", "title": "Old one" }), options());
            }
            "unknown" => self.unknown(),
            "slow" => {
                self.wait_for_cancel();
                return Some("cancelled");
            }
            "deaf" => {
                self.wait_for_cancel();
                thread::sleep(Duration::from_millis(100));
                self.say("finished anyway");
            }
            "hang" => {
                let child = Command::new("/bin/sleep").arg("60").stdin(Stdio::null()).stdout(Stdio::null()).spawn();
                self.say(&format!("pids {} {}", std::process::id(), child.map(|c| c.id()).unwrap_or_default()));
                thread::sleep(Duration::from_secs(60));
            }
            "crash" => std::process::exit(3),
            "endless" => {
                let block = vec![b'x'; 1024 * 1024];
                for _ in 0..64 {
                    raw(&block);
                }
                thread::sleep(Duration::from_secs(60));
            }
            "too-long" => {
                raw(&vec![b'y'; 5 * 1024 * 1024]);
                raw(b"\n");
                self.say("after the long line");
            }
            "garbage" => {
                raw(b"not json\n[1,2]\n{\"id\":true}\n{}\n\xff\xfe\n");
                write(&json!({ "jsonrpc": "2.0", "id": 999, "result": {} }));
                write(&json!({ "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": "other",
                    "update": { "sessionUpdate": "agent_message_chunk", "content": { "text": "not for us" } } } }));
                self.update(json!({ "sessionUpdate": "something_new", "x": 1 }));
                self.update(json!({ "sessionUpdate": "tool_call" }));
                self.say("still here");
            }
            "flood" => {
                for n in 0..600 {
                    self.update(json!({ "sessionUpdate": "tool_call", "toolCallId": format!("f{n}"), "title": "t" }));
                }
                for _ in 0..25_000 {
                    self.say("z");
                }
            }
            "control" => self.say("red\u{1b}[31m\r\u{202e}end"),
            "error" => {
                let error = json!({ "code": -32603, "message": "boom\u{1b}[0m" });
                write(&json!({ "jsonrpc": "2.0", "id": id, "error": error }));
                return None;
            }
            #[cfg(unix)]
            "probe" => self.say(&super::rig::probe()),
            #[cfg(unix)]
            "try" => self.say(&super::rig::attempts(first)),
            #[cfg(unix)]
            "storm" => self.say(&super::rig::storm()),
            #[cfg(unix)]
            "daemon" => {
                daemon();
                self.say("daemon started");
            }
            _ => self.say("?"),
        }
        Some("end_turn")
    }

    fn hello(&self) {
        let chunk = json!({ "type": "text", "text": "hmm" });
        self.update(json!({ "sessionUpdate": "agent_thought_chunk", "content": chunk }));
        self.say("hi");
        self.update(json!({ "sessionUpdate": "plan",
            "entries": [{ "content": "look", "priority": "low", "status": "completed" }] }));
        self.update(json!({ "sessionUpdate": "session_info_update", "title": "Greeting\nsecond" }));
        self.update(json!({ "sessionUpdate": "config_option_update",
            "configOptions": [{ "id": "m", "category": "model", "currentValue": "fake-2" }] }));
    }

    fn tools(&self) {
        let diff = json!([{ "type": "diff", "path": "/w/a.rs", "newText": "fn a() {}" }]);
        self.update(json!({ "sessionUpdate": "tool_call", "toolCallId": "c1", "title": "Edit a.rs", "kind": "edit",
            "status": "pending" }));
        self.update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "in_progress" }));
        self.update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "completed",
            "content": diff }));
        self.update(json!({ "sessionUpdate": "tool_call", "toolCallId": "c2", "title": "Never ends" }));
    }

    fn unknown(&self) {
        write(&json!({ "jsonrpc": "2.0", "method": "_vendor/notice", "params": {} }));
        let params = json!({ "sessionId": self.session, "path": "/etc/passwd" });
        write(&json!({ "jsonrpc": "2.0", "id": "r1", "method": "fs/read_text_file", "params": params }));
        if let Some(message) = read() {
            self.say(&format!("answer {} {}", message["id"], message["error"]["code"]));
        }
    }

    /// `false` when the agent ends.
    fn handle(&mut self, message: &Value) -> bool {
        let id = &message["id"];
        let params = &message["params"];
        let has = |flag: &str| self.flags.iter().any(|f| f == flag);
        match message["method"].as_str().unwrap_or_default() {
            "initialize" if has("mute") => {}
            "initialize" => {
                self.initialize = params.clone();
                let mut capabilities = json!({ "loadSession": has("load") });
                if has("resume") {
                    capabilities["sessionCapabilities"] = json!({ "resume": {} });
                }
                let version = if has("version2") { 2 } else { 1 };
                answer(id, json!({ "protocolVersion": version, "agentCapabilities": capabilities }));
            }
            "session/new" if has("auth") => {
                let error = json!({ "code": -32000, "message": "Authentication required" });
                write(&json!({ "jsonrpc": "2.0", "id": id, "error": error }));
            }
            "session/new" => {
                let model = json!([{ "id": "m", "category": "model", "currentValue": "fake-1" }]);
                answer(id, json!({ "sessionId": self.session, "configOptions": model }));
            }
            method @ ("session/load" | "session/resume") => {
                params["sessionId"].as_str().unwrap_or_default().clone_into(&mut self.session);
                if method == "session/load" {
                    self.say("replayed history");
                }
                answer(id, json!({}));
                self.say(method);
            }
            "session/prompt" => {
                let blocks = params["prompt"].as_array().cloned().unwrap_or_default();
                let texts: Vec<String> =
                    blocks.iter().filter_map(|block| block["text"].as_str().map(str::to_owned)).collect();
                if let Some(reason) = self.prompt(id, &texts) {
                    answer(id, json!({ "stopReason": reason }));
                }
            }
            _ => {}
        }
        true
    }
}

/// Leaves the process group, as a daemon does, and keeps writing to `beat` in the folder.
#[cfg(unix)]
fn daemon() {
    use std::os::unix::process::CommandExt;
    let beat = "i=0; while :; do i=$((i+1)); echo $i > beat; sleep 0.02; done";
    let _ = Command::new("/bin/sh")
        .args(["-c", beat])
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

pub fn run(flags: &[String]) {
    let mut agent = Agent { session: "sess-1".to_owned(), flags: flags.to_vec(), initialize: Value::Null };
    while let Some(message) = read() {
        if !agent.handle(&message) {
            break;
        }
    }
}
