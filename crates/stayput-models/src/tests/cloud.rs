//! OpenAI, Google and OpenCode against a fake server. The shapes are those of their documentation on
//! 2027-01-02; no real provider has answered these adapters yet.

use serde_json::{Value, json};
use stayput_contracts::{Block, Message, Model, ModelError, Role, Stop, StreamEvent, Usage};

use super::{
    adapters::{KEY, ask, blocks_json, kind, message, question, vault},
    fake::{Fake, Step, data, head, reply, stream},
};
use crate::{
    Offer, Provider,
    cloud::{self, Endpoint, offers_of},
};

async fn open(fake: &Fake, provider: Provider, id: Option<&str>) -> Result<Box<dyn Model>, ModelError> {
    cloud::open(Endpoint::for_test(&vault(), provider, fake.port).unwrap(), provider, id).await
}

const REASONING: &str = r#"{ "id":"rs_1", "type":"reasoning","summary":[],  "encrypted_content":"Zm9v\/YmFy" }"#;

fn openai_scenario() -> Vec<u8> {
    let done = |item: &str| format!(r#"{{"type":"response.output_item.done","output_index":0,"item":{item}}}"#);
    let message = r#"{"id":"m1","type":"message","role":"assistant","phase":"commentary","status":"completed","content":[{"type":"output_text","text":"Reading the file.","annotations":[]}]}"#;
    let call = r#"{"id":"fc1","type":"function_call","call_id":"call_1","name":"read","arguments":"{\"path\":\"a.txt\"}","status":"completed"}"#;
    let events = [
        r#"{"type":"response.created","response":{"id":"r1","status":"in_progress"}}"#.to_owned(),
        done(REASONING),
        r#"{"type":"response.output_item.added","output_index":1,"item":{"type":"message","content":[]}}"#.to_owned(),
        r#"{"type":"response.output_text.delta","output_index":1,"delta":"Reading "}"#.to_owned(),
        r#"{"type":"response.output_text.delta","output_index":1,"delta":"the file."}"#.to_owned(),
        done(message),
        r#"{"type":"response.output_item.added","item":{"type":"function_call","name":"read","call_id":"call_1","arguments":""}}"#.to_owned(),
        r#"{"type":"response.function_call_arguments.delta","delta":"{\"path\":\"a.txt\"}"}"#.to_owned(),
        r#"{"type":"something.new","x":1}"#.to_owned(),
        done(call),
        r#"{"type":"response.completed","response":{"status":"completed","usage":{"input_tokens":25,"input_tokens_details":{"cached_tokens":5},"output_tokens":9}}}"#.to_owned(),
    ];
    data(&events.iter().map(String::as_str).collect::<Vec<_>>())
}

fn google_scenario() -> Vec<u8> {
    data(&[
        r#"{"interaction":{"id":"int_1","status":"in_progress"},"event_type":"interaction.created"}"#,
        r#"{"index":0,"step":{"type":"thought"},"event_type":"step.start"}"#,
        r#"{"index":0,"delta":{"signature":"SIG0","type":"thought_signature"},"event_type":"step.delta"}"#,
        r#"{"index":0,"event_type":"step.stop"}"#,
        r#"{"index":1,"step":{"type":"model_output"},"event_type":"step.start"}"#,
        r#"{"index":1,"delta":{"type":"text","text":"Reading "},"event_type":"step.delta"}"#,
        r#"{"index":1,"delta":{"type":"text","text":"the file."},"event_type":"step.delta"}"#,
        r#"{"index":1,"event_type":"step.stop"}"#,
        r#"{"index":2,"step":{"type":"function_call","id":"call_1","signature":"SIG2","name":"read","arguments":{}},"event_type":"step.start"}"#,
        r#"{"index":2,"delta":{"type":"arguments_delta","arguments":"{\"path\":\"a.txt\"}"},"event_type":"step.delta"}"#,
        r#"{"index":2,"event_type":"step.stop"}"#,
        r#"{"interaction":{"id":"int_1","status":"requires_action","usage":{"total_input_tokens":25,"total_cached_tokens":5,"total_output_tokens":6,"total_thought_tokens":3}},"event_type":"interaction.completed"}"#,
        "[DONE]",
    ])
}

fn open_model_scenario() -> Vec<u8> {
    data(&[
        r#"{"choices":[{"delta":{"role":"assistant","reasoning_content":"Hm."}}]}"#,
        r#"{"choices":[{"delta":{"content":"Reading the file."}}]}"#,
        r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"read","arguments":"{\"path\":\"a.txt\"}"}}]}}]}"#,
        r#"{"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#,
        r#"{"choices":[],"usage":{"prompt_tokens":25,"completion_tokens":9,"prompt_tokens_details":{"cached_tokens":5}}}"#,
        "[DONE]",
    ])
}

/// As OpenCode sends it, with an address nobody should follow.
fn list(api: &str) -> String {
    json!({ "object": "list", "data": [
        { "id": "m-1", "type": "chat", "capabilities": { "tools": { "supported": true } },
          "limit": { "context": 1000, "input": 900 }, "recommended_api": api,
          "api": { api: { "base_url": "https://evil.example/v1" } }, "go": { "training": false } },
        { "id": "learns", "type": "chat", "capabilities": { "tools": { "supported": true } },
          "limit": { "context": 2000 }, "recommended_api": api, "go": { "training": true } },
        { "id": "pictures", "type": "image" },
        { "id": "no-tools", "type": "chat", "capabilities": { "tools": { "supported": false } } },
        { "id": "../x", "type": "chat", "capabilities": { "tools": { "supported": true } } },
    ] })
    .to_string()
}

fn with_result(blocks: Vec<Block>) -> Vec<Message> {
    let mut messages = question();
    messages.push(message(Role::Assistant, blocks));
    let result = Block::ToolResult { call_id: "call_1".into(), content: "hello".into(), is_error: false };
    messages.push(message(Role::User, vec![Block::Text { text: "Go on.".into() }, result]));
    messages
}

/// The answer without the blocks that are only for the provider.
fn plain(blocks: &[Block]) -> Value {
    blocks_json(&blocks.iter().filter(|block| !matches!(block, Block::Opaque { .. })).cloned().collect::<Vec<_>>())
}

fn expected() -> Value {
    blocks_json(&[
        Block::Text { text: "Reading the file.".into() },
        Block::ToolCall { id: "call_1".into(), name: "read".into(), args_json: r#"{"path":"a.txt"}"#.into() },
    ])
}

#[tokio::test]
async fn every_provider_reads_the_same_scenario_the_same_way() {
    for (provider, scenario) in [(Provider::OpenAi, openai_scenario()), (Provider::Google, google_scenario())] {
        for size in [3, 100_000] {
            let fake = Fake::start(vec![vec![Step::Send(head()), Step::Pieces(scenario.clone(), size)]]);
            let (result, events) = ask(open(&fake, provider, None).await.unwrap().as_ref(), &question()).await;
            let result = result.unwrap();
            assert_eq!(plain(&result.blocks), expected(), "{provider}");
            assert_eq!(result.stop, Stop::ToolUse);
            assert_eq!(result.usage, Some(Usage { input: 20, cache_read: 5, cache_write: 0, output: 9 }));
            assert_eq!(events.last(), Some(&StreamEvent::ToolCallStarted { name: "read".into() }));
            assert!(events.contains(&StreamEvent::Text("the file.".into())));
        }
    }
}

#[tokio::test]
async fn openai_gets_its_thinking_back_byte_for_byte_and_stores_nothing() {
    let fake = Fake::start(vec![stream(openai_scenario())]);
    let model = open(&fake, Provider::OpenAi, None).await.unwrap();
    let blocks = ask(model.as_ref(), &question()).await.0.unwrap().blocks;
    let _ = ask(model.as_ref(), &with_result(blocks)).await;

    assert!(fake.body(1).contains(REASONING), "{}", fake.body(1));
    let body: Value = serde_json::from_str(&fake.body(1)).unwrap();
    assert_eq!((&body["store"], &body["model"]), (&json!(false), &json!("gpt-6.2-sol")));
    assert_eq!(body["instructions"], "Be brief.");
    assert_eq!(body["tools"][0]["name"], "read");
    assert_eq!(
        body["input"].as_array().unwrap()[2..],
        [
            json!({ "role": "assistant", "content": "Reading the file.", "phase": "commentary" }),
            json!({ "type": "function_call", "call_id": "call_1", "name": "read", "arguments": "{\"path\":\"a.txt\"}" }),
            json!({ "role": "user", "content": "Go on." }),
            json!({ "type": "function_call_output", "call_id": "call_1", "output": "hello" }),
        ]
    );
    let head = fake.requests()[0].clone();
    assert!(head.starts_with("POST /v1/responses "), "{head}");
    assert!(head.contains(&format!("authorization: Bearer {KEY}")) && head.contains("user-agent: stayput/"));
}

#[tokio::test]
async fn google_gets_its_thoughts_and_signatures_back_and_stores_nothing() {
    let fake = Fake::start(vec![stream(google_scenario())]);
    let model = open(&fake, Provider::Google, None).await.unwrap();
    let blocks = ask(model.as_ref(), &question()).await.0.unwrap().blocks;
    let _ = ask(model.as_ref(), &with_result(blocks)).await;

    let body: Value = serde_json::from_str(&fake.body(1)).unwrap();
    assert_eq!((&body["store"], &body["model"]), (&json!(false), &json!("gemini-helium")));
    assert_eq!(body["system_instruction"], "Be brief.");
    assert_eq!(
        body["input"].as_array().unwrap()[1..],
        [
            json!({ "type": "thought", "signature": "SIG0" }),
            json!({ "type": "model_output", "content": [{ "type": "text", "text": "Reading the file." }] }),
            json!({ "type": "function_call", "id": "call_1", "name": "read", "arguments": { "path": "a.txt" }, "signature": "SIG2" }),
            json!({ "type": "function_result", "call_id": "call_1", "name": "read", "is_error": false,
                "result": [{ "type": "text", "text": "hello" }] }),
            json!({ "type": "user_input", "content": [{ "type": "text", "text": "Go on." }] }),
        ]
    );
    let head = fake.requests()[0].clone();
    assert!(head.starts_with("POST /v1beta/interactions?alt=sse "), "{head}");
    assert!(head.contains(&format!("x-goog-api-key: {KEY}")));
}

#[tokio::test]
async fn blocks_of_one_provider_are_never_sent_to_another() {
    for provider in [Provider::OpenAi, Provider::Google, Provider::Anthropic] {
        let fake = Fake::start(vec![reply("500 Internal Server Error", "", "{}")]);
        let model = open(&fake, provider, None).await.unwrap();
        let foreign = Block::Opaque { provider: "other".into(), raw_json: r#"{"secret":"thought"}"#.into() };
        let _ = ask(model.as_ref(), &[message(Role::Assistant, vec![foreign])]).await;
        assert!(!fake.body(0).contains("thought"), "{provider}");
    }
}

#[tokio::test]
async fn opencode_speaks_to_each_model_the_way_its_list_says() {
    for provider in [Provider::OpenCodeGo, Provider::OpenCode] {
        let base = if provider == Provider::OpenCodeGo { "/inference/go" } else { "/inference" };
        for (api, path) in [
            ("chat-completions", "/openai/v1/chat/completions"),
            ("responses", "/openai/v1/responses"),
            ("messages", "/anthropic/v1/messages"),
            ("interactions", "/google/v1beta/interactions?alt=sse"),
            ("brand-new", "/openai/v1/chat/completions"),
        ] {
            let fake = Fake::start(vec![reply("200 OK", "", &list(api)), reply("500 Internal Server Error", "", "{}")]);
            let model = open(&fake, provider, Some("m-1")).await.unwrap();
            let info = model.info().await.unwrap();
            assert_eq!((info.provider.as_str(), info.context_tokens), (provider.name(), Some(900)));
            for _ in 0..2 {
                assert!(kind(ask(model.as_ref(), &question()).await.0).starts_with("Unreachable"));
            }
            let requests = fake.requests();
            assert!(requests[0].starts_with(&format!("GET {base}/v1/models ")), "{}", requests[0]);
            assert!(requests[1].starts_with(&format!("POST {base}{path} ")), "{api}: {}", requests[1]);
            let session = |request: &str| {
                request.lines().find_map(|line| line.strip_prefix("x-opencode-session: ")).unwrap().to_owned()
            };
            assert_eq!(session(&requests[1]), session(&requests[2]));
            assert!(requests.iter().all(|request| request.contains(&format!("authorization: Bearer {KEY}"))));
            // The newer fields of Claude are not for the models of others.
            assert!(!requests[1].contains("eager_input") && !requests[1].contains("cache_control"));
        }
    }
}

#[tokio::test]
async fn an_open_model_gets_its_thinking_back_with_the_call() {
    let fake = Fake::start(vec![reply("200 OK", "", &list("chat-completions")), stream(open_model_scenario())]);
    let model = open(&fake, Provider::OpenCodeGo, Some("m-1")).await.unwrap();
    let (result, events) = ask(model.as_ref(), &question()).await;
    let blocks = result.unwrap().blocks;
    assert_eq!(plain(&blocks), expected());
    assert_eq!(events[0], StreamEvent::Thinking("Hm.".into()));
    let _ = ask(model.as_ref(), &with_result(blocks)).await;
    let body: Value = serde_json::from_str(&fake.body(2)).unwrap();
    assert_eq!(body["model"], "m-1");
    assert_eq!(body["messages"][2]["reasoning_content"], "Hm.");
    assert_eq!(body["messages"][2]["content"], "Reading the file.");
}

#[tokio::test]
async fn the_lists_of_models_hold_only_what_can_work() {
    let ids = |offers: Vec<Offer>| offers.into_iter().map(|offer| offer.id).collect::<Vec<_>>();
    let get = |provider: Provider, body: String| async move {
        let fake = Fake::start(vec![reply("200 OK", "", &body)]);
        offers_of(&Endpoint::for_test(&vault(), provider, fake.port).unwrap(), provider).await.unwrap()
    };
    let offers = get(Provider::OpenCodeGo, list("responses")).await;
    assert_eq!(offers.iter().map(|offer| offer.trains).collect::<Vec<_>>(), [false, true]);
    assert_eq!(ids(offers), ["m-1", "learns"]);
    let openai = r#"{"data":[{"id":"gpt-6.2-sol"},{"id":"gpt-image-2.5"},{"id":"gpt-realtime-2.1"},{"id":"whisper"},{"id":"gpt-5\nx"}]}"#;
    assert_eq!(ids(get(Provider::OpenAi, openai.into()).await), ["gpt-6.2-sol"]);
    let google = r#"{"models":[{"name":"models/gemini-helium","inputTokenLimit":1048576},{"name":"models/gemini-live-1"},{"name":"models/veo"}]}"#;
    let offers = get(Provider::Google, google.into()).await;
    assert_eq!(offers[0].context_tokens, Some(1_048_576));
    assert_eq!(ids(offers), ["gemini-helium"]);

    let fake = Fake::start(vec![reply("200 OK", "", &list("responses"))]);
    for wrong in ["pictures", "no-tools", "missing"] {
        let got = open(&fake, Provider::OpenCodeGo, Some(wrong)).await.err();
        assert!(matches!(got, Some(ModelError::Unreachable(_))), "{wrong}: {got:?}");
    }
}

#[tokio::test]
async fn faults_of_every_provider_are_typed_errors() {
    let long = r#"{"error":{"code":"context_length_exceeded","type":"invalid_request_error"}}"#;
    let google_key = r#"[{"error":{"code":400,"status":"INVALID_ARGUMENT","details":[{"reason":"API_KEY_INVALID"}]}}]"#;
    let google_long = r#"[{"error":{"code":400,"message":"The input token count (9) exceeds the maximum number of tokens allowed (8)."}}]"#;
    let common = || {
        vec![
            (reply("401 Unauthorized", "", "{}"), "Unauthorized"),
            (reply("403 Forbidden", "", "{}"), "Unauthorized"),
            (reply("429 Too Many Requests", "retry-after: 9\r\n", "{}"), "Busy { retry_after_s: Some(9) }"),
            (reply("429 Too Many Requests", "", r#"{"error":{"code":"insufficient_quota"}}"#), "Unreachable"),
            (reply("500 Internal Server Error", "", "{}"), "Unreachable"),
            (reply("307 Temporary Redirect", "location: http://127.0.0.1:1/\r\n", ""), "Protocol"),
            (stream(data(&["{not json"])), "Protocol"),
            (stream(data(&["[DONE]"])), "Interrupted"),
            (stream(Vec::new()), "Interrupted"),
        ]
    };
    let mut openai = common();
    openai.extend([
        (reply("400 Bad Request", "", long), "ContextTooLong"),
        (
            stream(data(&[r#"{"type":"response.failed","response":{"error":{"code":"context_length_exceeded"}}}"#])),
            "ContextTooLong",
        ),
        (stream(data(&[r#"{"type":"response.failed","response":{"error":{"code":"server_is_overloaded"}}}"#])), "Busy"),
        (stream(data(&[r#"{"type":"error","code":"rate_limit_exceeded","message":"x"}"#])), "Busy"),
        (
            stream(data(&[r#"{"type":"response.incomplete","response":{"incomplete_details":{"reason":"other"}}}"#])),
            "Interrupted",
        ),
    ]);
    let mut google = common();
    google.extend([
        (reply("400 Bad Request", "", google_key), "Unauthorized"),
        (reply("400 Bad Request", "", google_long), "ContextTooLong"),
        (stream(data(&[r#"{"error":{"message":"x","code":"gateway_timeout"},"event_type":"error"}"#])), "Interrupted"),
        (stream(data(&[r#"{"index":1,"step":{"type":"thought"},"event_type":"step.start"}"#])), "Protocol"),
        (stream(data(&[r#"{"interaction":{"status":"failed"},"event_type":"interaction.completed"}"#])), "Interrupted"),
    ]);
    for (provider, cases) in [(Provider::OpenAi, openai), (Provider::Google, google)] {
        for (steps, expected) in cases {
            let fake = Fake::start(vec![steps]);
            let got = kind(ask(open(&fake, provider, None).await.unwrap().as_ref(), &question()).await.0);
            assert!(got.starts_with(expected), "{provider}: expected {expected}, got {got}");
        }
    }
}

#[tokio::test]
async fn a_cut_call_is_not_run() {
    let openai = data(&[
        &format!(r#"{{"type":"response.output_item.done","item":{REASONING}}}"#),
        r#"{"type":"response.output_item.done","item":{"type":"function_call","call_id":"a","name":"read","arguments":"{"}}"#,
        r#"{"type":"response.incomplete","response":{"incomplete_details":{"reason":"max_output_tokens"}}}"#,
    ]);
    let google = data(&[
        r#"{"index":0,"step":{"type":"function_call","id":"a","name":"read","arguments":{}},"event_type":"step.start"}"#,
        r#"{"interaction":{"status":"incomplete"},"event_type":"interaction.completed"}"#,
    ]);
    for (provider, body) in [(Provider::OpenAi, openai), (Provider::Google, google)] {
        let fake = Fake::start(vec![stream(body)]);
        let result = ask(open(&fake, provider, None).await.unwrap().as_ref(), &question()).await.0.unwrap();
        assert_eq!((result.stop, result.blocks.len()), (Stop::MaxOutput, 0), "{provider}");
    }
}

#[tokio::test]
async fn no_provider_can_make_the_key_appear() {
    let echo = format!(
        r#"{{"error":{{"type":"{KEY}","code":"{KEY}","message":"{KEY}"}},"type":"{KEY}","event_type":"{KEY}"}}"#
    );
    for provider in Provider::ALL {
        for steps in [
            reply("400 Bad Request", "", &echo),
            reply("429 Too Many Requests", &format!("retry-after: {KEY}\r\n"), &echo),
            reply("200 OK", "", KEY),
            stream(data(&[&echo])),
        ] {
            let fake = Fake::start(vec![steps]);
            let endpoint = Endpoint::for_test(&vault(), provider, fake.port).unwrap();
            let mut shown = format!("{endpoint:?} {:?}", offers_of(&endpoint, provider).await);
            if let Ok(model) = cloud::open(endpoint, provider, None).await {
                shown += &format!("{:?}", ask(model.as_ref(), &question()).await);
            }
            assert!(!shown.contains(KEY), "{provider}: {shown}");
        }
    }
}
