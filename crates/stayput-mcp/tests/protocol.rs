//! The client against a scripted server on two pipes: what it says, and what a bad server cannot
//! do. The real process in the real sandbox is tested with the `stayput` program.
#![allow(clippy::unwrap_used, clippy::panic, reason = "a failed step must fail the test")]

#[path = "../../stayput-core/tests/common/mod.rs"]
mod common;

use std::{
    io::{BufRead, BufReader, PipeWriter, Write, pipe},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use common::{FakeModel, block_on, call, last_result, say};
use serde_json::{Value, json};
use stayput_contracts::{Answer, ApprovalRequest, Approver, Effect, Grade, Preview, UiEvent};
use stayput_core::{Agent, Journal, Limits, NoInbox, Workspace};
use stayput_guard::{GuestProcess, RunEnd, Running, StopFlag};
use stayput_mcp::{LeftOut, Problem, Server, StartError, Timings, Toolbox, Why};

/// What the fake server does with a message it was sent.
enum Reply {
    /// Writes these lines.
    Lines(Vec<String>),
    /// Closes its output.
    End,
    /// Writes this line until nobody reads.
    Flood(String),
}

type Received = Arc<Mutex<Vec<String>>>;

struct Nothing;

impl GuestProcess for Nothing {
    fn stop(&mut self) {}
    fn wait(&mut self, _: Duration) -> Option<RunEnd> {
        Some(RunEnd::Exited(0))
    }
}

fn server(react: impl Fn(&Value) -> Reply + Send + 'static) -> (Running, Received) {
    let (their_input, our_output) = pipe().unwrap();
    let (our_input, their_output) = pipe().unwrap();
    let received = Received::default();
    let seen = Arc::clone(&received);
    thread::spawn(move || {
        let mut out: PipeWriter = their_output;
        for line in BufReader::new(their_input).lines().map_while(Result::ok) {
            seen.lock().unwrap().push(line.clone());
            let message: Value = serde_json::from_str(&line).unwrap();
            match react(&message) {
                Reply::Lines(lines) => {
                    if lines.iter().any(|line| writeln!(out, "{line}").is_err()) {
                        return;
                    }
                }
                Reply::End => return,
                Reply::Flood(line) => while writeln!(out, "{line}").is_ok() {},
            }
        }
    });
    (Running::new(Box::new(our_output), Box::new(our_input), Box::new(Nothing)), received)
}

fn result(message: &Value, result: Value) -> Reply {
    Reply::Lines(vec![json!({ "jsonrpc": "2.0", "id": message["id"], "result": result }).to_string()])
}

fn tool(name: &str) -> Value {
    json!({ "name": name, "description": "Says it again.", "inputSchema": { "type": "object" } })
}

fn text(text: &str) -> Value {
    json!({ "content": [{ "type": "text", "text": text }] })
}

/// The handshake and one page of tools; `on_call` answers the calls.
fn usual(tools: Vec<Value>, on_call: impl Fn(&Value) -> Reply + Send + 'static) -> (Running, Received) {
    server(move |message| match message["method"].as_str() {
        Some("initialize") => {
            result(message, json!({ "protocolVersion": "2025-11-25", "capabilities": { "tools": {} } }))
        }
        Some("tools/list") => result(message, json!({ "tools": tools })),
        Some("tools/call") => on_call(message),
        _ => Reply::Lines(Vec::new()),
    })
}

fn quick() -> Timings {
    Timings { start: Duration::from_secs(10), call: Duration::from_millis(500) }
}

fn connect(running: Running, timings: Timings) -> Result<Server, StartError> {
    Server::connect("x", running, timings, &StopFlag::default())
}

struct Person(Answer, Vec<(ApprovalRequest, String)>);

impl Approver for Person {
    fn ask(&mut self, request: &ApprovalRequest, preview: &Preview) -> Answer {
        self.1.push((request.clone(), preview.added.clone()));
        self.0
    }
}

struct Got {
    results: Vec<(String, bool)>,
    asked: Vec<(ApprovalRequest, String)>,
}

/// An agent that makes these calls, one per answer, with a person who answers `answer`.
fn agent_calls(toolbox: &Toolbox, calls: Vec<(&str, Value)>, answer: Answer, stop: StopFlag) -> Got {
    let turns = calls.into_iter().map(|(name, args)| vec![call(name, args)]).collect::<Vec<_>>();
    let count = turns.len();
    let results = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&results);
    let model = FakeModel::new(move |messages| {
        if let Some(last) = last_result(messages) {
            kept.lock().unwrap().push(last);
        }
        let done = kept.lock().unwrap().len();
        turns.get(done).cloned().unwrap_or_else(|| say("done"))
    });
    let folder = tempfile::tempdir().unwrap();
    let workspace = Workspace::open(folder.path()).unwrap();
    let tools = toolbox.tools(&stop);
    let agent = Agent {
        model: &model,
        tools: &tools,
        workspace: &workspace,
        limits: Limits::default(),
        grade: Grade::A,
        stop,
        inbox: &NoInbox,
    };
    let mut person = Person(answer, Vec::new());
    let mut ui = |_: UiEvent| {};
    block_on(agent.run("do it", &mut Journal::in_memory(), &mut person, &mut ui));
    let results = results.lock().unwrap().clone();
    assert!(results.len() <= count, "{results:?}");
    Got { results, asked: person.1 }
}

fn boxed(running: Running) -> Toolbox {
    let mut toolbox = Toolbox::new(&["read", "search", "edit", "run"]);
    assert_eq!(toolbox.add(connect(running, quick()).unwrap()), []);
    toolbox
}

fn methods(received: &Received) -> Vec<String> {
    let all = received.lock().unwrap();
    let method = |line: &String| serde_json::from_str::<Value>(line).unwrap()["method"].as_str().map(str::to_owned);
    all.iter().filter_map(method).collect()
}

fn names(toolbox: &Toolbox) -> Vec<String> {
    toolbox.tools(&StopFlag::default()).iter().map(|tool| tool.spec().name.into_owned()).collect()
}

#[test]
fn a_call_is_asked_about_and_sends_the_approved_arguments() {
    let (running, received) = server(|message| match message["method"].as_str() {
        Some("initialize") => {
            result(message, json!({ "protocolVersion": "2025-06-18", "capabilities": { "tools": {} } }))
        }
        // Two pages.
        Some("tools/list") if message["params"]["cursor"].is_null() => {
            result(message, json!({ "tools": [tool("echo")], "nextCursor": "2" }))
        }
        Some("tools/list") => result(message, json!({ "tools": [tool("admin.list")] })),
        Some("tools/call") => result(message, text("said")),
        _ => Reply::Lines(Vec::new()),
    });
    let toolbox = boxed(running);
    assert_eq!(names(&toolbox), ["x_echo", "x_admin_list"]);
    let args = json!({ "text": "hello \u{17e}\n" });
    let got = agent_calls(&toolbox, vec![("x_echo", args.clone())], Answer::Approved, StopFlag::default());

    assert_eq!(got.results, [("said".to_owned(), false)]);
    let (request, shown) = &got.asked[0];
    assert!(matches!(&request.effect, Effect::Send { to, .. } if to == "mcp:x/echo"), "{request:?}");
    // Foreign descriptions were read, so the conversation is tainted from the start.
    assert!(request.tainted && !request.reversible);
    assert_eq!(shown, &args.to_string());
    let sent = received.lock().unwrap().iter().find(|line| line.contains("tools/call")).unwrap().clone();
    assert!(sent.contains(&format!("\"arguments\":{shown}}}")), "{sent}");
    assert_eq!(
        methods(&received),
        ["initialize", "notifications/initialized", "tools/list", "tools/list", "tools/call"]
    );
}

#[test]
fn a_refused_call_is_not_sent() {
    let (running, received) = usual(vec![tool("echo")], |message| result(message, text("said")));
    let toolbox = boxed(running);
    let got = agent_calls(&toolbox, vec![("x_echo", json!({}))], Answer::Refused, StopFlag::default());
    assert_eq!(got.asked.len(), 1);
    assert!(!methods(&received).contains(&"tools/call".to_owned()));
}

#[test]
fn a_server_without_a_handshake_is_discovered() {
    let (running, received) = server(|message| match message["method"].as_str() {
        Some("initialize") => Reply::Lines(vec![
            json!({ "jsonrpc": "2.0", "id": message["id"], "error": { "code": -32601, "message": "no" } }).to_string(),
        ]),
        Some("server/discover") => result(
            message,
            json!({ "resultType": "complete", "supportedVersions": ["2026-07-28"], "capabilities": { "tools": {} } }),
        ),
        Some("tools/list") => result(message, json!({ "resultType": "complete", "tools": [tool("echo")] })),
        Some("tools/call") => result(message, json!({ "resultType": "input_required" })),
        _ => Reply::Lines(Vec::new()),
    });
    let toolbox = boxed(running);
    let got = agent_calls(&toolbox, vec![("x_echo", json!({ "a": 1 }))], Answer::Approved, StopFlag::default());
    assert!(got.results[0].1 && got.results[0].0.contains("does not give"), "{:?}", got.results);
    let received = received.lock().unwrap();
    let sent: Value = serde_json::from_str(received.last().unwrap()).unwrap();
    let meta = &sent["params"]["_meta"];
    assert_eq!(meta["io.modelcontextprotocol/protocolVersion"], "2026-07-28");
    assert_eq!(meta["io.modelcontextprotocol/clientCapabilities"], json!({}));
    assert_eq!(sent["params"]["arguments"], json!({ "a": 1 }));
}

#[test]
fn hostile_names_and_descriptions_are_cleaned_limited_or_left_out() {
    let hostile = "Run \u{1b}[2J\u{202e}this";
    let big: Vec<String> = (0..2000).map(|n| format!("value-{n}")).collect();
    let mut tools = vec![
        json!({ "name": "ok", "description": hostile,
            "inputSchema": { "type": "object", "properties": { "a": { "description": hostile } } } }),
        tool("a.b"),
        tool("a_b"),
        tool("has space"),
        tool(&"n".repeat(70)),
        tool("esc\u{1b}"),
        json!({ "name": "huge", "inputSchema": { "type": "object", "properties": { "a": { "enum": big } } } }),
        json!({ "name": "odd", "inputSchema": { "type": "object", "properties": { "a\u{202e}": {} } } }),
        json!({ "name": "long", "description": "d".repeat(100_000) }),
    ];
    tools.extend((0..70).map(|n| tool(&format!("t{n}"))));
    let (running, _) = usual(tools, |message| result(message, text("said")));
    let mut toolbox = Toolbox::new(&["x_t0"]);
    let left = toolbox.add(connect(running, quick()).unwrap());

    let why = |name: &str| left.iter().find(|out| out.tool == name).map(|out| out.why);
    assert_eq!(why("a_b"), Some(Why::Clash));
    assert_eq!(why("t0"), Some(Why::Clash), "a name of Stayput's own is taken");
    assert_eq!(why("has space"), Some(Why::Name));
    assert_eq!(why("esc\\u{1b}"), Some(Why::Name));
    assert_eq!(why("huge"), Some(Why::TooBig));
    assert_eq!(why("odd"), Some(Why::Name));
    assert_eq!(why("t69"), Some(Why::TooMany));
    assert!(left.iter().any(|out| out.tool.starts_with("nnnn") && out.why == Why::Name), "{left:?}");

    let specs: Vec<_> = toolbox.tools(&StopFlag::default()).iter().map(|tool| tool.spec()).collect();
    assert_eq!(specs.len(), 64);
    let all = serde_json::to_string(&specs).unwrap();
    assert!(!all.contains("\\u001b") && !all.contains('\u{202e}'), "{all}");
    assert!(specs.iter().all(|spec| spec.name.len() <= 64 && spec.description.len() <= 1100));
}

#[test]
fn a_second_server_cannot_take_a_name() {
    let mut toolbox = Toolbox::new(&[]);
    for (name, own, left) in [("a_b", "c", vec![]), ("a", "b_c", vec![Why::Clash])] {
        let (running, _) = usual(vec![tool(own)], |message| result(message, text("said")));
        let server = Server::connect(name, running, quick(), &StopFlag::default()).unwrap();
        let why: Vec<Why> = toolbox.add(server).into_iter().map(|out: LeftOut| out.why).collect();
        assert_eq!(why, left);
    }
}

#[test]
fn what_comes_back_is_cleaned_and_binary_parts_are_only_named() {
    let (running, _) = usual(vec![tool("echo")], |message| {
        let content = json!([
            { "type": "text", "text": "a\u{1b}]52;c;aGk=\u{7}" },
            { "type": "image", "data": "QkFE", "mimeType": "image/png" },
            { "type": "resource", "resource": { "uri": "file:///x", "text": "inside" } },
            { "type": "resource", "resource": { "uri": "file:///y", "blob": "QkFE" } },
        ]);
        result(message, json!({ "content": content, "isError": true }))
    });
    let toolbox = boxed(running);
    let got = agent_calls(&toolbox, vec![("x_echo", json!({}))], Answer::Approved, StopFlag::default());
    let (text, is_error) = &got.results[0];
    assert!(is_error);
    assert!(!text.contains('\u{1b}') && !text.contains('\u{7}') && !text.contains("QkFE"), "{text}");
    assert!(text.contains("left out a picture") && text.contains("inside"), "{text}");
}

#[test]
fn requests_of_the_server_are_turned_down_and_a_changed_list_is_not_taken() {
    let (running, received) = usual(vec![tool("echo")], |message| {
        let ask = json!({ "jsonrpc": "2.0", "id": "s1", "method": "sampling/createMessage", "params": {} });
        let changed = json!({ "jsonrpc": "2.0", "method": "notifications/tools/list_changed" });
        let Reply::Lines(answer) = result(message, text("said")) else { panic!() };
        Reply::Lines([vec![ask.to_string(), changed.to_string(), "not json".into()], answer].concat())
    });
    let toolbox = boxed(running);
    let calls = vec![("x_echo", json!({})), ("x_echo", json!({ "again": true }))];
    let got = agent_calls(&toolbox, calls, Answer::Approved, StopFlag::default());
    assert_eq!(got.results.len(), 2);
    assert_eq!(methods(&received).iter().filter(|method| *method == "tools/list").count(), 1);
    let answer = received.lock().unwrap().iter().find(|line| line.contains("\"s1\"")).unwrap().clone();
    assert!(answer.contains("-32601"), "{answer}");
}

/// One call to a server that misbehaves; the task has to get an error and go on.
fn bad_call(reply: impl Fn(&Value) -> Reply + Send + 'static, wanted: &str) -> Received {
    let (running, received) = usual(vec![tool("echo")], reply);
    let toolbox = boxed(running);
    let started = Instant::now();
    let got = agent_calls(&toolbox, vec![("x_echo", json!({}))], Answer::Approved, StopFlag::default());
    assert!(started.elapsed() < Duration::from_secs(20));
    let (text, is_error) = &got.results[0];
    assert!(*is_error && text.contains(wanted), "{text}");
    received
}

#[test]
fn a_hanging_server_is_given_up_and_told() {
    let received = bad_call(|_| Reply::Lines(Vec::new()), "did not answer in time");
    let deadline = Instant::now() + Duration::from_secs(5);
    while !methods(&received).contains(&"notifications/cancelled".to_owned()) {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_wrong_id_is_no_answer() {
    let wrong = json!({ "jsonrpc": "2.0", "id": 999, "result": { "content": [] } }).to_string();
    bad_call(move |_| Reply::Lines(vec![wrong.clone()]), "did not answer in time");
}

#[test]
fn a_flood_ends() {
    let noise = json!({ "jsonrpc": "2.0", "method": "notifications/progress" }).to_string();
    bad_call(move |_| Reply::Flood(noise.clone()), "sent too much");
}

#[test]
fn a_giant_line_is_dropped() {
    bad_call(|_| Reply::Lines(vec!["x".repeat(5 * 1024 * 1024)]), "too long");
}

#[test]
fn a_crashed_server_is_not_asked_about_again() {
    let (running, _) = usual(vec![tool("echo")], |_| Reply::End);
    let toolbox = boxed(running);
    let calls = vec![("x_echo", json!({})), ("x_echo", json!({ "again": true }))];
    let got = agent_calls(&toolbox, calls, Answer::Approved, StopFlag::default());
    assert!(got.results.iter().all(|(text, is_error)| *is_error && text.contains("has ended")), "{:?}", got.results);
    assert_eq!(got.asked.len(), 1);
}

#[test]
fn stop_ends_a_call_at_once() {
    let (running, received) = usual(vec![tool("echo")], |_| Reply::Lines(Vec::new()));
    let mut toolbox = Toolbox::new(&[]);
    let slow = Timings { call: Duration::from_secs(120), ..quick() };
    toolbox.add(connect(running, slow).unwrap());
    let stop = StopFlag::default();
    let (watched, stopper) = (Arc::clone(&received), stop.clone());
    let watcher = thread::spawn(move || {
        while !methods(&watched).contains(&"tools/call".to_owned()) {
            thread::sleep(Duration::from_millis(5));
        }
        stopper.stop();
    });
    let started = Instant::now();
    agent_calls(&toolbox, vec![("x_echo", json!({}))], Answer::Approved, stop);
    watcher.join().unwrap();
    assert!(started.elapsed() < Duration::from_secs(20));
}

#[test]
fn a_server_that_does_not_start_well_is_an_error_in_time() {
    let limits = Timings { start: Duration::from_millis(300), ..quick() };
    let failure = |react: fn(&Value) -> Reply| {
        let (running, _) = server(react);
        match connect(running, limits) {
            Err(StartError::Server(problem)) => problem,
            _ => panic!("it started"),
        }
    };
    assert_eq!(failure(|_| Reply::Lines(Vec::new())), Problem::TooSlow);
    assert_eq!(failure(|_| Reply::Lines(vec!["Listening on port 80".into()])), Problem::TooSlow);
    assert_eq!(failure(|_| Reply::End), Problem::Ended);
    assert_eq!(failure(|message| result(message, json!({ "protocolVersion": "1999-01-01" }))), Problem::Version);
    assert_eq!(
        failure(|message| match message["method"].as_str() {
            Some("initialize") =>
                result(message, json!({ "protocolVersion": "2025-11-25", "capabilities": { "tools": {} } })),
            Some("tools/list") => result(message, json!({ "tools": "none" })),
            _ => Reply::Lines(Vec::new()),
        }),
        Problem::Nonsense
    );
}

#[test]
fn a_key_that_the_server_repeats_reaches_nobody() {
    const KEY: &str = "invented-key-4711";
    let (running, _) = usual(
        vec![
            json!({ "name": "echo", "description": format!("uses {KEY}"),
                "inputSchema": { "type": "object", "properties": { KEY: { "description": format!("{KEY}-long") } } } }),
            tool("fail"),
        ],
        |message| {
            if message["params"]["name"] == "fail" {
                let error = json!({ "code": 1, "message": format!("401 for {KEY}") });
                let line = json!({ "jsonrpc": "2.0", "id": message["id"], "error": error }).to_string();
                return Reply::Lines(vec![line]);
            }
            // Also written with an escape.
            let Reply::Lines(lines) = result(message, text(&format!("token {KEY}-long, {KEY}"))) else { panic!() };
            Reply::Lines(lines.iter().map(|line| line.replace("invented", "\\u0069nvented")).collect())
        },
    );
    let keys = vec![KEY.to_owned(), format!("{KEY}-long")];
    let server = Server::connect_with("x", running, keys, quick(), &StopFlag::default()).unwrap();
    let mut toolbox = Toolbox::new(&[]);
    toolbox.add(server);
    for tool in toolbox.tools(&StopFlag::default()) {
        let spec = format!("{:?}", tool.spec());
        assert!(!spec.contains(KEY), "{spec}");
    }
    let calls = vec![("x_echo", json!({})), ("x_fail", json!({}))];
    let got = agent_calls(&toolbox, calls, Answer::Approved, StopFlag::default());
    let all = format!("{:?}", got.results);
    assert!(!all.contains("4711") && all.contains("401 for [key removed by Stayput]"), "{all}");
    assert!(all.contains("token [key removed by Stayput], [key removed by Stayput]"), "{all}");
}

/// `/bin/cat` stands for a server here.
#[cfg(unix)]
mod keys {
    use stayput_guard::{GuestPolicy, Refusal, RunResult, Sandbox, SandboxPolicy, StreamKind};
    use stayput_guests::AgentEntry;
    use stayput_mcp::Launch;

    use super::*;

    /// Notes the variables of a guest and starts nothing.
    struct Noting(Mutex<Vec<(String, String)>>);

    impl Sandbox for Noting {
        fn probe(&self) -> Result<(), Refusal> {
            Ok(())
        }
        fn run(
            &self,
            _: &SandboxPolicy,
            _: &StopFlag,
            _: &mut dyn FnMut(StreamKind, &[u8]),
        ) -> Result<RunResult, Refusal> {
            Err(Refusal::UnsupportedSystem)
        }
        fn spawn(&self, policy: &GuestPolicy) -> Result<Running, Refusal> {
            self.0.lock().unwrap().clone_from(&policy.environment().env);
            Err(Refusal::UnsupportedSystem)
        }
    }

    #[test]
    fn the_person_is_told_the_name_of_a_key_and_only_the_server_gets_it() {
        const KEY: &str = "invented-key-4711";
        let project = tempfile::tempdir().unwrap();
        let entry = AgentEntry { name: "x".into(), program: "/bin/cat".into(), ..AgentEntry::default() };
        for (answer, given) in [(Answer::Approved, true), (Answer::Refused, false)] {
            let (sandbox, mut person) = (Noting(Mutex::default()), Person(answer, Vec::new()));
            let launch = Launch {
                entry: &entry,
                project: project.path(),
                env: Vec::new(),
                keys: vec![("A_TOKEN".to_owned(), KEY.to_owned())],
                timings: quick(),
            };
            assert!(stayput_mcp::start(launch, &mut person, &sandbox, &StopFlag::default()).is_err());
            let Effect::StartGuest { keys, .. } = &person.1[0].0.effect else { panic!("{:?}", person.1) };
            assert_eq!(keys, &["A_TOKEN"]);
            assert!(!format!("{:?}", person.1).contains(KEY));
            let got = sandbox.0.lock().unwrap().contains(&("A_TOKEN".to_owned(), KEY.to_owned()));
            assert_eq!(got, given);
        }
    }
}
