//! The Messages API, checked against platform.claude.com on 2026-12-30 (API version 2026-10-21).
//!
//! History is append only: thinking blocks are bound to `system`, `tools` and all earlier messages,
//! so everything sent is built from the request alone, and blocks Stayput does not understand go back
//! exactly as they came.

mod stream_answer;

use std::time::Instant;

use reqwest::{
    Method, RequestBuilder,
    header::{HeaderName, HeaderValue},
};
use serde::Serialize;
use serde_json::{Value, json, value::RawValue};
use stayput_contracts::{
    Block, Completion, Message, Model, ModelError, ModelFuture, ModelInfo, ModelRequest, Role, StreamEvent,
};

use crate::{
    cloud::{Endpoint, raw, room},
    stream::{Events, protocol},
};
use stream_answer::Answer;

const VERSION: HeaderName = HeaderName::from_static("anthropic-version");

/// The Messages API, at Anthropic or at a provider that speaks it.
#[derive(Debug)]
pub(crate) struct Anthropic {
    pub endpoint: Endpoint,
    model: String,
}

impl Anthropic {
    pub fn new(endpoint: Endpoint, model: &str) -> Self {
        Self { endpoint, model: model.to_owned() }
    }

    /// Models of others behind the same API do not know the newer fields.
    fn is_claude(&self) -> bool {
        self.model.starts_with("claude-")
    }

    fn versioned(request: RequestBuilder) -> RequestBuilder {
        request.header(VERSION, HeaderValue::from_static("2026-10-21"))
    }

    async fn load_info(&self) -> Result<ModelInfo, ModelError> {
        let request = Self::versioned(self.endpoint.request(Method::GET, &format!("/v1/models/{}", self.model)));
        let reply = self.endpoint.read_json(request).await?;
        Ok(self.endpoint.info(&self.model, reply["max_input_tokens"].as_u64()))
    }

    async fn count(&self, request: ModelRequest<'_>) -> Result<Option<u64>, ModelError> {
        let body = self.body(&request)?;
        let request = Self::versioned(self.endpoint.post("/v1/messages/count_tokens", &body)?);
        Ok(self.endpoint.read_json(request).await?["input_tokens"].as_u64())
    }

    async fn stream(
        &self,
        request: ModelRequest<'_>,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<Completion, ModelError> {
        let started = Instant::now();
        let mut body = self.body(&request)?;
        body.max_tokens = Some(room(request.max_output));
        body.stream = Some(true);
        // The API puts the cache mark on the last block itself, so no block is changed by us.
        body.cache_control = self.is_claude().then(|| json!({ "type": "ephemeral" }));
        let request = Self::versioned(self.endpoint.post("/v1/messages", &body)?);
        let mut events = Events::new(self.endpoint.open(request).await?);
        let mut answer = Answer::new(self.endpoint.provider);
        loop {
            for data in events.next().await? {
                if answer.add(&data, started, on_event)? {
                    return answer.finish(started);
                }
            }
        }
    }

    fn body<'a>(&'a self, request: &ModelRequest<'a>) -> Result<Body<'a>, ModelError> {
        let tools = request
            .tools
            .iter()
            .map(|tool| {
                let mut value =
                    json!({ "name": tool.name, "description": tool.description, "input_schema": tool.schema });
                if self.is_claude() {
                    // Without it a long value arrives in one piece after a long silence, which looks
                    // like a stuck model. Stayput checks the arguments itself.
                    value["eager_input_streaming"] = json!(true);
                }
                value
            })
            .collect();
        let mut messages = Vec::new();
        for message in request.messages {
            let content = content(message, self.endpoint.provider)?;
            if !content.is_empty() {
                let role = if message.role == Role::User { "user" } else { "assistant" };
                messages.push(Turn { role, content });
            }
        }
        let system = request.system;
        Ok(Body { model: &self.model, max_tokens: None, system, tools, messages, stream: None, cache_control: None })
    }
}

impl Model for Anthropic {
    fn info(&self) -> ModelFuture<'_, ModelInfo> {
        Box::pin(self.load_info())
    }

    fn count_tokens<'a>(&'a self, request: ModelRequest<'a>) -> ModelFuture<'a, Option<u64>> {
        Box::pin(self.count(request))
    }

    fn complete<'a>(
        &'a self,
        request: ModelRequest<'a>,
        on_event: &'a mut dyn FnMut(StreamEvent),
    ) -> ModelFuture<'a, Completion> {
        Box::pin(self.stream(request, on_event))
    }
}

/// The order of fields does not matter to the API, but the same request must give the same bytes.
#[derive(Serialize)]
struct Body<'a> {
    model: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_tokens: Option<u32>,
    #[serde(skip_serializing_if = "str::is_empty")]
    system: &'a str,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tools: Vec<Value>,
    messages: Vec<Turn>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stream: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cache_control: Option<Value>,
}

#[derive(Serialize)]
struct Turn {
    role: &'static str,
    content: Vec<Box<RawValue>>,
}

fn content(message: &Message, own: &str) -> Result<Vec<Box<RawValue>>, ModelError> {
    let mut blocks: Vec<&Block> = message.blocks.iter().collect();
    if message.role == Role::User {
        // The API wants results of tools before any text of the same message.
        blocks.sort_by_key(|block| !matches!(block, Block::ToolResult { .. }));
    }
    let mut out = Vec::new();
    for block in blocks {
        let value = match block {
            Block::Text { text } if text.is_empty() => continue,
            Block::Text { text } => json!({ "type": "text", "text": text }),
            Block::ToolCall { id, name, args_json } => {
                json!({ "type": "tool_use", "id": id, "name": name, "input": input(args_json) })
            }
            Block::ToolResult { call_id, content, is_error } => {
                json!({ "type": "tool_result", "tool_use_id": call_id, "content": content, "is_error": is_error })
            }
            Block::Opaque { provider, raw_json } => {
                if provider == own {
                    out.push(raw(raw_json)?);
                }
                continue;
            }
        };
        let raw = serde_json::value::to_raw_value(&value).map_err(|_| protocol("the request could not be written"))?;
        out.push(raw);
    }
    Ok(out)
}

/// The APIs take only an object here. Arguments the model got wrong are shown to it as text.
pub(crate) fn input(args_json: &str) -> Value {
    match serde_json::from_str::<Value>(args_json) {
        Ok(value) if value.is_object() => value,
        _ => json!({ "INVALID_JSON": args_json }),
    }
}
