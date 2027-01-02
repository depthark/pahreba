use std::{net::TcpListener, time::Duration, time::Instant};

use serde_json::{Value, json};
use stayput_contracts::{
    Block, Completion, Message, Model, ModelError, ModelRequest, Role, Stop, StreamEvent, ToolSpec, Usage,
};

use super::fake::{Fake, Step, data, head, named, reply, stream};
use crate::{OpenAiChat, Provider, Vault, anthropic::Anthropic, cloud::Endpoint, openai_chat::find_on, stream::Limits};

/// Invented. Upper case and digits, so that it cannot hide inside an ordinary word.
pub const KEY: &str = "sk-ant-TEST-0000-SECRETKEY-42";

pub fn tools() -> Vec<ToolSpec> {
    let schema = json!({ "type": "object", "properties": { "path": { "type": "string" } } });
    vec![ToolSpec { name: "read".into(), description: "Reads a file.".into(), schema }]
}

pub fn message(role: Role, blocks: Vec<Block>) -> Message {
    Message { role, blocks }
}

pub fn question() -> Vec<Message> {
    vec![message(Role::User, vec![Block::Text { text: "What is in a.txt?".to_owned() }])]
}

pub fn vault() -> Vault {
    let vault = Vault::memory();
    for provider in Provider::ALL {
        vault.save(provider.key(), KEY).unwrap();
    }
    vault
}

fn anthropic(fake: &Fake) -> Anthropic {
    let endpoint = Endpoint::for_test(&vault(), Provider::Anthropic, fake.port).unwrap();
    Anthropic::new(endpoint, Provider::Anthropic.default_model())
}

fn openai(fake: &Fake) -> OpenAiChat {
    OpenAiChat::local(fake.port).unwrap()
}

pub async fn ask(model: &dyn Model, messages: &[Message]) -> (Result<Completion, ModelError>, Vec<StreamEvent>) {
    let tools = tools();
    let request = ModelRequest { system: "Be brief.", tools: &tools, messages, max_output: 100 };
    let mut events = Vec::new();
    let result = model.complete(request, &mut |event| events.push(event)).await;
    (result, events)
}

pub fn blocks_json(blocks: &[Block]) -> Value {
    serde_json::to_value(blocks).unwrap()
}

const START: &str = r#"{"type":"message_start","message":{"usage":{"input_tokens":20,"cache_read_input_tokens":5,"cache_creation_input_tokens":2,"output_tokens":1}}}"#;
const STOP: &str = r#"{"type":"message_stop"}"#;
const TEXT_START: &str = r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#;

fn delta(index: usize, delta: Value) -> String {
    json!({ "type": "content_block_delta", "index": index, "delta": delta }).to_string()
}

fn start(index: usize, block: &str) -> String {
    format!(r#"{{"type":"content_block_start","index":{index},"content_block":{block}}}"#)
}

fn end(index: usize) -> String {
    format!(r#"{{"type":"content_block_stop","index":{index}}}"#)
}

fn stopped(reason: &str) -> String {
    json!({ "type": "message_delta", "delta": { "stop_reason": reason }, "usage": { "output_tokens": 9 } }).to_string()
}

fn anthropic_events(events: &[String]) -> Vec<u8> {
    named(&events.iter().map(String::as_str).collect::<Vec<_>>())
}

/// The scenario both adapters must read the same way: some text, then one call.
fn anthropic_scenario() -> Vec<u8> {
    anthropic_events(&[
        START.to_owned(),
        TEXT_START.to_owned(),
        r#"{"type":"ping"}"#.to_owned(),
        r#"{"type":"something_new","x":1}"#.to_owned(),
        delta(0, json!({ "type": "text_delta", "text": "Čtu " })),
        delta(0, json!({ "type": "text_delta", "text": "soubor." })),
        end(0),
        start(1, r#"{"type":"tool_use","id":"call_1","name":"read","input":{}}"#),
        delta(1, json!({ "type": "input_json_delta", "partial_json": "" })),
        delta(1, json!({ "type": "input_json_delta", "partial_json": "{\"path\":" })),
        delta(1, json!({ "type": "input_json_delta", "partial_json": "\"a.txt\"}" })),
        end(1),
        stopped("tool_use"),
        STOP.to_owned(),
    ])
}

fn openai_scenario() -> Vec<u8> {
    data(&[
        r#"{"choices":[{"delta":{"role":"assistant","content":null}}]}"#,
        r#"{"choices":[{"delta":{"content":"Čtu "}}]}"#,
        r#"{"choices":[{"delta":{"content":"soubor."}}]}"#,
        r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","type":"function","function":{"name":"read","arguments":""}}]}}]}"#,
        r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"path\":"}}]}}]}"#,
        r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"a.txt\"}"}}]}}]}"#,
        r#"{"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#,
        r#"{"choices":[],"usage":{"prompt_tokens":25,"completion_tokens":9,"prompt_tokens_details":{"cached_tokens":5}},"timings":{"predicted_per_second":135.0}}"#,
        "[DONE]",
    ])
}

#[tokio::test]
async fn one_scenario_gives_equal_blocks_through_both_adapters() {
    let expected = vec![
        Block::Text { text: "Čtu soubor.".to_owned() },
        Block::ToolCall {
            id: "call_1".to_owned(),
            name: "read".to_owned(),
            args_json: r#"{"path":"a.txt"}"#.to_owned(),
        },
    ];
    // Pieces of three bytes cut lines and letters in the middle.
    for size in [3, 100_000] {
        let cloud = Fake::start(vec![vec![Step::Send(head()), Step::Pieces(anthropic_scenario(), size)]]);
        let local = Fake::start(vec![vec![Step::Send(head()), Step::Pieces(openai_scenario(), size)]]);
        let (cloud_result, cloud_events) = ask(&anthropic(&cloud), &question()).await;
        let (local_result, local_events) = ask(&openai(&local), &question()).await;
        let (cloud_result, local_result) = (cloud_result.unwrap(), local_result.unwrap());
        assert_eq!(blocks_json(&cloud_result.blocks), blocks_json(&expected));
        assert_eq!(blocks_json(&local_result.blocks), blocks_json(&expected));
        assert_eq!((cloud_result.stop, local_result.stop), (Stop::ToolUse, Stop::ToolUse));
        assert_eq!(cloud_events, local_events);
        assert_eq!(local_result.usage, Some(Usage { input: 20, cache_read: 5, cache_write: 0, output: 9 }));
        assert_eq!(cloud_result.usage, Some(Usage { input: 20, cache_read: 5, cache_write: 2, output: 9 }));
    }
}

#[tokio::test]
async fn blocks_stayput_does_not_understand_go_back_byte_for_byte_and_the_prefix_does_not_change() {
    // Odd spacing, key order and escapes must survive.
    let redacted = r#"{ "type":"redacted_thinking",  "data":"Zm9v\/YmFy\u00e9" }"#;
    let unknown = r#"{"zeta":1,"type":"brand_new_block","alpha":[2,  3]}"#;
    let first = anthropic_events(&[
        START.to_owned(),
        start(0, r#"{"type":"thinking","thinking":"","signature":""}"#),
        delta(0, json!({ "type": "thinking_delta", "thinking": "Hm." })),
        delta(0, json!({ "type": "signature_delta", "signature": "SIG==" })),
        end(0),
        start(1, redacted),
        end(1),
        start(2, unknown),
        end(2),
        start(3, r#"{"type":"tool_use","id":"t1","name":"read","input":{}}"#),
        delta(3, json!({ "type": "input_json_delta", "partial_json": "{\"path\":\"a.txt\"}" })),
        end(3),
        stopped("tool_use"),
        STOP.to_owned(),
    ]);
    let fake = Fake::start(vec![stream(first)]);
    let model = anthropic(&fake);
    let mut messages = question();
    let (result, events) = ask(&model, &messages).await;
    let result = result.unwrap();
    assert!(events.contains(&StreamEvent::Thinking("Hm.".to_owned())));
    let raws: Vec<&str> = result
        .blocks
        .iter()
        .filter_map(|block| match block {
            Block::Opaque { raw_json, .. } => Some(raw_json.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(raws.len(), 3);
    assert_eq!(
        serde_json::from_str::<Value>(raws[0]).unwrap(),
        json!({ "type": "thinking", "thinking": "Hm.", "signature": "SIG==" })
    );
    assert_eq!(&raws[1..], [redacted, unknown]);

    messages.push(message(Role::Assistant, result.blocks.clone()));
    // Text before the result: the API wants the result first.
    messages.push(message(
        Role::User,
        vec![
            Block::Text { text: "Go on.".to_owned() },
            Block::ToolResult { call_id: "t1".to_owned(), content: "x".to_owned(), is_error: false },
        ],
    ));
    let _ = ask(&model, &messages).await;

    let (one, two) = (fake.body(0), fake.body(1));
    for raw in &raws {
        assert!(two.contains(raw), "{raw} changed on the way back: {two}");
    }
    let (one, two): (Value, Value) = (serde_json::from_str(&one).unwrap(), serde_json::from_str(&two).unwrap());
    assert_eq!(one["system"], two["system"]);
    assert_eq!(one["tools"], two["tools"]);
    assert_eq!(one["messages"][0], two["messages"][0]);
    let roles: Vec<&str> =
        two["messages"].as_array().unwrap().iter().filter_map(|message| message["role"].as_str()).collect();
    assert_eq!(roles, ["user", "assistant", "user"]);
    assert_eq!(two["messages"][1]["content"][3]["input"], json!({ "path": "a.txt" }));
    assert_eq!(two["messages"][2]["content"][0]["type"], "tool_result");
    assert_eq!(two["cache_control"], json!({ "type": "ephemeral" }));
    let head = fake.requests()[0].to_lowercase();
    assert!(head.starts_with("post /v1/messages "));
    assert!(head.contains("anthropic-version: 2026-10-21"));
    assert!(head.contains(&format!("x-api-key: {}", KEY.to_lowercase())));
}

#[tokio::test]
async fn calls_count_only_when_the_answer_ended_to_run_them() {
    let cut = anthropic_events(&[
        START.to_owned(),
        start(0, r#"{"type":"tool_use","id":"t1","name":"read","input":{}}"#),
        delta(0, json!({ "type": "input_json_delta", "partial_json": "{\"pa" })),
        stopped("max_tokens"),
        STOP.to_owned(),
    ]);
    let (result, _) = ask(&anthropic(&Fake::start(vec![stream(cut)])), &question()).await;
    let result = result.unwrap();
    assert_eq!((result.stop, result.blocks.len()), (Stop::MaxOutput, 0));

    let cut = data(&[
        r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"a","function":{"name":"read","arguments":"{"}}]}}]}"#,
        r#"{"choices":[{"delta":{},"finish_reason":"length"}]}"#,
        "[DONE]",
    ]);
    let (result, _) = ask(&openai(&Fake::start(vec![stream(cut)])), &question()).await;
    let result = result.unwrap();
    assert_eq!((result.stop, result.blocks.len()), (Stop::MaxOutput, 0));
}

#[tokio::test]
async fn interleaved_calls_single_bytes_and_missing_ids_still_make_two_calls() {
    let piece = |index: usize, function: Value| {
        json!({ "choices": [{ "delta": { "tool_calls": [{ "index": index, "id": "", "function": function }] } }] })
            .to_string()
    };
    let mut events = vec![piece(0, json!({ "name": "read" })), piece(1, json!({ "name": "read" }))];
    let (first, second) = (r#"{"path":"a"}"#, r#"{"path":"bb"}"#);
    for at in 0..second.len() {
        for (index, args) in [(0, first), (1, second)] {
            if let Some(byte) = args.get(at..at + 1) {
                events.push(piece(index, json!({ "arguments": byte })));
            }
        }
    }
    events.push(r#"{"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#.to_owned());
    events.push("[DONE]".to_owned());
    let body: String = events.iter().map(|event| format!(": note\r\ndata: {event}\r\n\r\n")).collect();
    let fake = Fake::start(vec![stream(body.into_bytes())]);
    let (result, _) = ask(&openai(&fake), &question()).await;
    let result = result.unwrap();
    let calls: Vec<(&str, &str)> = result
        .blocks
        .iter()
        .filter_map(|block| match block {
            Block::ToolCall { id, args_json, .. } => Some((id.as_str(), args_json.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(calls.iter().map(|call| call.1).collect::<Vec<_>>(), [first, second]);
    assert!(!calls[0].0.is_empty() && !calls[1].0.is_empty() && calls[0].0 != calls[1].0);
    // Without usage and timings nothing is made up.
    assert_eq!(result.usage, None);
}

#[tokio::test]
async fn thinking_is_shown_and_never_becomes_part_of_the_answer() {
    let body = data(&[
        r#"{"choices":[{"delta":{"reasoning_content":"Let me think."}}]}"#,
        r#"{"choices":[{"delta":{"content":"4"},"finish_reason":"stop"}]}"#,
        "[DONE]",
    ]);
    let (result, events) = ask(&openai(&Fake::start(vec![stream(body)])), &question()).await;
    assert_eq!(blocks_json(&result.unwrap().blocks), blocks_json(&[Block::Text { text: "4".to_owned() }]));
    assert_eq!(events[0], StreamEvent::Thinking("Let me think.".to_owned()));
}

pub fn kind(result: Result<Completion, ModelError>) -> String {
    match result {
        Ok(completion) => format!("completion {:?}", completion.blocks),
        Err(error) => format!("{error:?}"),
    }
}

async fn openai_kind(steps: Vec<Step>) -> String {
    kind(ask(&openai(&Fake::start(vec![steps])), &question()).await.0)
}

async fn anthropic_kind(steps: Vec<Step>) -> String {
    kind(ask(&anthropic(&Fake::start(vec![steps])), &question()).await.0)
}

#[tokio::test]
async fn faults_of_the_local_engine_are_typed_errors() {
    let text = r#"{"choices":[{"delta":{"content":"Hi"}}]}"#;
    let overflow = r#"{"error":{"code":400,"type":"exceed_context_size_error"}}"#;
    let cases: Vec<(Vec<Step>, &str)> = vec![
        // No finish_reason.
        (stream(data(&[text, "[DONE]"])), "Interrupted"),
        // Cut before the end.
        (stream(data(&[text])), "Interrupted"),
        (stream(data(&[text, r#"{"error":{"code":500,"type":"server_error"}}"#])), "Interrupted"),
        (stream(data(&[overflow])), "ContextTooLong"),
        (reply("400 Bad Request", "", overflow), "ContextTooLong"),
        (stream(data(&["{not json"])), "Protocol"),
        (stream(vec![b'x'; 5 * 1024 * 1024]), "Protocol"),
        (reply("503 Service Unavailable", "", "{}"), "Loading"),
        (reply("429 Too Many Requests", "retry-after: 7\r\n", "{}"), "Busy { retry_after_s: Some(7) }"),
        (reply("302 Found", "location: http://127.0.0.1:1/\r\n", ""), "Protocol"),
        (reply("401 Unauthorized", "", "{}"), "Unauthorized"),
    ];
    for (steps, expected) in cases {
        let got = openai_kind(steps).await;
        assert!(got.starts_with(expected), "expected {expected}, got {got}");
    }
}

#[tokio::test]
async fn faults_of_the_cloud_are_typed_errors() {
    let mid = |error: &str| {
        let error = format!(r#"{{"type":"error","error":{error}}}"#);
        stream(anthropic_events(&[START.to_owned(), TEXT_START.to_owned(), error]))
    };
    let too_long = r#"{"type":"error","error":{"type":"invalid_request_error","message":"prompt is too long: 9 > 8"}}"#;
    let cases: Vec<(Vec<Step>, &str)> = vec![
        (mid(r#"{"type":"overloaded_error"}"#), "Busy"),
        (mid(r#"{"type":"api_error"}"#), "Interrupted"),
        // Ends without message_stop.
        (stream(anthropic_events(&[START.to_owned(), stopped("end_turn")])), "Interrupted"),
        // Stops without saying why.
        (stream(anthropic_events(&[START.to_owned(), STOP.to_owned()])), "Interrupted"),
        (stream(data(&["{not json"])), "Protocol"),
        (
            stream(anthropic_events(&[
                START.to_owned(),
                start(0, r#"{"type":"new_block"}"#),
                delta(0, json!({ "type": "new_delta" })),
            ])),
            "Protocol",
        ),
        (reply("400 Bad Request", "", too_long), "ContextTooLong"),
        (reply("413 Payload Too Large", "", "{}"), "ContextTooLong"),
        (reply("429 Too Many Requests", "retry-after: 12\r\n", "{}"), "Busy { retry_after_s: Some(12) }"),
        (reply("529 Overloaded", "retry-after: soon\r\n", "{}"), "Busy { retry_after_s: None }"),
        (reply("500 Internal Server Error", "", "{}"), "Unreachable"),
        (reply("401 Unauthorized", "", "{}"), "Unauthorized"),
        (reply("402 Payment Required", "", "{}"), "Unreachable"),
        (reply("404 Not Found", "", "{}"), "Unreachable"),
    ];
    for (steps, expected) in cases {
        let got = anthropic_kind(steps).await;
        assert!(got.starts_with(expected), "expected {expected}, got {got}");
    }
}

fn short() -> Limits {
    Limits {
        first_byte: Duration::from_millis(200),
        between_chunks: Duration::from_millis(200),
        turn: Duration::from_millis(600),
    }
}

#[tokio::test]
async fn a_stuck_model_is_stopped_and_the_connection_dropped() {
    let text = data(&[r#"{"choices":[{"delta":{"content":"Hi"}}]}"#]);
    let again = data(&[r#"{"choices":[{"delta":{"content":"round and round and round. "}}]}"#]);
    let ping = b": ping\n\n".to_vec();
    for (name, steps) in [
        ("no headers", vec![Step::Hold]),
        ("headers only", vec![Step::Send(head()), Step::Hold]),
        ("gap", vec![Step::Send(head()), Step::Send(text), Step::Hold]),
        ("endless pings", vec![Step::Send(head()), Step::Endless(ping, 20)]),
        ("repeats", vec![Step::Send(head()), Step::Endless(again, 0)]),
    ] {
        let fake = Fake::start(vec![steps]);
        let mut model = openai(&fake);
        model.limits = short();
        if name == "repeats" {
            model.limits = Limits::default();
        }
        let started = Instant::now();
        let got = kind(ask(&model, &question()).await.0);
        assert_eq!(got, "Stuck", "{name}");
        assert!(started.elapsed() < Duration::from_secs(5), "{name}");
        assert!(fake.saw_disconnect().await, "{name}: the connection stayed open");
    }
    let fake = Fake::start(vec![vec![Step::Send(head()), Step::Hold]]);
    let mut model = anthropic(&fake);
    model.endpoint.limits = short();
    assert_eq!(kind(ask(&model, &question()).await.0), "Stuck");
    assert!(fake.saw_disconnect().await);
}

#[tokio::test]
async fn info_and_counting() {
    let models = r#"{"data":[{"id":"small.gguf","meta":{"n_ctx":8192}}]}"#;
    let fake = Fake::start(vec![reply("200 OK", "", models), reply("200 OK", "", r#"{"input_tokens":271}"#)]);
    let model = openai(&fake);
    assert_eq!(model.info().await.unwrap().context_tokens, Some(8192));
    let request = ModelRequest { system: "s", tools: &[], messages: &question(), max_output: 1 };
    assert_eq!(model.count_tokens(request).await.unwrap(), Some(271));
    assert!(fake.requests()[1].starts_with("POST /v1/chat/completions/input_tokens "));

    let fake = Fake::start(vec![
        reply("200 OK", "", r#"{"id":"claude-sonnet-5-6","max_input_tokens":1000000}"#),
        reply("200 OK", "", r#"{"input_tokens":30}"#),
    ]);
    let model = anthropic(&fake);
    assert_eq!(model.info().await.unwrap().context_tokens, Some(1_000_000));
    assert_eq!(model.count_tokens(request).await.unwrap(), Some(30));
    assert!(fake.requests()[0].starts_with("GET /v1/models/claude-sonnet-5-6 "));
    assert!(fake.requests()[1].starts_with("POST /v1/messages/count_tokens "));
    assert!(!fake.body(1).contains("max_tokens") && !fake.body(1).contains("cache_control"));
}

#[tokio::test]
async fn looking_for_an_engine_takes_under_a_second_when_none_answers() {
    // Ports that accept a connection and never answer are the slow case.
    let silent: Vec<TcpListener> = (0..2).map(|_| TcpListener::bind("127.0.0.1:0").unwrap()).collect();
    let ports = [silent[0].local_addr().unwrap().port(), silent[1].local_addr().unwrap().port()];
    let started = Instant::now();
    assert!(find_on(ports).await.is_none());
    assert!(started.elapsed() < Duration::from_secs(1), "{:?}", started.elapsed());

    let fake = Fake::start(vec![reply("200 OK", "", r#"{"data":[{"id":"m"}]}"#)]);
    assert!(find_on([ports[0], fake.port]).await.is_some());
}

#[tokio::test]
async fn vault_key_appears_in_no_error_or_debug_output() {
    // A hostile or broken server that sends the key back in every place it can.
    let echo = format!(r#"{{"type":"error","error":{{"type":"{KEY}","message":"{KEY}"}}}}"#);
    let faults = [
        reply("400 Bad Request", "", &echo),
        reply("500 Internal Server Error", "", &echo),
        reply("429 Too Many Requests", &format!("retry-after: {KEY}\r\n"), &echo),
        reply("200 OK", "", KEY),
        stream(data(&[&echo])),
        stream(data(&[&format!(r#"{{"type":"{KEY}","index":"{KEY}"}}"#)])),
        stream(anthropic_events(&[stopped(KEY), STOP.to_owned()])),
    ];
    for steps in faults {
        let model = anthropic(&Fake::start(vec![steps]));
        let (result, events) = ask(&model, &question()).await;
        let shown = match result {
            Ok(completion) => format!("{completion:?}"),
            Err(error) => format!("{error} {error:?}"),
        };
        assert!(!format!("{shown} {events:?} {model:?}").contains(KEY), "{shown} {model:?}");
    }
    let vault = vault();
    assert!(!format!("{vault:?} {:?}", vault.key_for("anthropic", "api.anthropic.com")).contains(KEY));
    let unreachable = Anthropic::new(Endpoint::for_test(&vault, Provider::Anthropic, 1).unwrap(), "m");
    let (result, _) = ask(&unreachable, &question()).await;
    assert!(!format!("{result:?}").contains(KEY));
}

#[tokio::test]
async fn vault_key_does_not_follow_a_redirect_to_another_host() {
    let other = Fake::start(vec![reply("200 OK", "", "{}")]);
    let location = format!("location: http://127.0.0.1:{}/v1/messages\r\n", other.port);
    let fake = Fake::start(vec![reply("307 Temporary Redirect", &location, "")]);
    let model = anthropic(&fake);
    assert!(ask(&model, &question()).await.0.is_err());
    assert!(model.info().await.is_err());
    assert_eq!(fake.requests().len(), 2);
    assert!(other.requests().is_empty());
}

#[tokio::test]
async fn a_model_name_cannot_change_the_address() {
    for provider in Provider::ALL {
        for name in ["", "a/b", "x?y=1", "../models", "..", "a b"] {
            let got = crate::connect(&vault(), provider, Some(name)).await;
            assert!(matches!(got.err(), Some(ModelError::Protocol(_))), "{provider} {name}");
        }
        let got = crate::connect(&Vault::memory(), provider, None).await;
        assert!(matches!(got.err(), Some(ModelError::Unauthorized)), "{provider}");
    }
}
