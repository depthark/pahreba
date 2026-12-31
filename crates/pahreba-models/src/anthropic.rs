//! CONTRACT: the public functions are changed only by the lead architect. Built in wave 2.
//!
//! The Messages API, checked against platform.claude.com on 2026-12-30 (API version 2026-10-21).
//!
//! History is append only: thinking blocks are bound to `system`, `tools` and all earlier messages,
//! so everything sent is built from the request alone, and blocks Pahreba does not understand go back
//! exactly as they came.

mod stream_answer;

use std::time::{Duration, Instant};

use pahreba_contracts::{
    Block, Completion, Locality, Message, Model, ModelError, ModelFuture, ModelInfo, ModelRequest, Role, StreamEvent,
};
use reqwest::header::HeaderValue;
use serde::Serialize;
use serde_json::{Value, json, value::RawValue};

use crate::{
    stream::{self, Events, Limits, Open, protocol, unreachable},
    vault::{Vault, VaultError},
};
use stream_answer::Answer;

/// The only place the key is ever sent.
const HOST: &str = "api.anthropic.com";
const VERSION: &str = "2026-10-21";
const PROVIDER: &str = "anthropic";

/// The Anthropic Messages API.
#[derive(Debug)]
pub struct Anthropic {
    client: reqwest::Client,
    base: String,
    model: String,
    /// Marked sensitive, so it prints as `Sensitive`.
    key: HeaderValue,
    pub(crate) limits: Limits,
}

impl Anthropic {
    pub const DEFAULT_MODEL: &str = "claude-sonnet-5-6";

    /// # Errors
    /// [`ModelError::Unauthorized`] when no key is saved.
    pub fn new(vault: &Vault, model: &str) -> Result<Self, ModelError> {
        Self::connect(vault, model, format!("https://{HOST}"), true)
    }

    /// For the fake server of this crate's tests. It does not exist in any other build.
    #[cfg(test)]
    pub(crate) fn for_test(vault: &Vault, model: &str, port: u16) -> Result<Self, ModelError> {
        Self::connect(vault, model, format!("http://127.0.0.1:{port}"), false)
    }

    fn connect(vault: &Vault, model: &str, base: String, https_only: bool) -> Result<Self, ModelError> {
        // The name becomes part of an address.
        if model.is_empty() || !model.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_')) {
            return Err(protocol("this is not a model name"));
        }
        let key = vault.key_for(PROVIDER, HOST).map_err(|error| match error {
            VaultError::NoKey(_) => ModelError::Unauthorized,
            other => ModelError::Unreachable(other.to_string()),
        })?;
        let mut key = HeaderValue::from_str(key.expose()).map_err(|_| ModelError::Unauthorized)?;
        key.set_sensitive(true);
        // No redirects and no proxy from the environment: the key goes to one host directly.
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .https_only(https_only)
            .connect_timeout(Duration::from_secs(20))
            .build()
            .map_err(unreachable)?;
        Ok(Self { client, base, model: model.to_owned(), key, limits: Limits::default() })
    }

    fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.client
            .request(method, format!("{}{path}", self.base))
            .header("x-api-key", self.key.clone())
            .header("anthropic-version", VERSION)
    }

    fn post(&self, path: &str, body: &Body<'_>) -> Result<reqwest::RequestBuilder, ModelError> {
        let body = serde_json::to_string(body).map_err(|_| protocol("the request could not be written"))?;
        Ok(self.request(reqwest::Method::POST, path).header("content-type", "application/json").body(body))
    }

    async fn load_info(&self) -> Result<ModelInfo, ModelError> {
        let request = self.request(reqwest::Method::GET, &format!("/v1/models/{}", self.model));
        let reply = self.read_json(request).await?;
        Ok(ModelInfo {
            provider: PROVIDER.to_owned(),
            id: self.model.clone(),
            context_tokens: reply["max_input_tokens"].as_u64(),
            locality: Locality::Cloud,
        })
    }

    /// A short request with a small JSON reply.
    async fn read_json(&self, request: reqwest::RequestBuilder) -> Result<Value, ModelError> {
        let mut open = stream::send(request.timeout(Duration::from_secs(30)), self.limits).await?;
        check(&mut open).await?;
        let text = stream::body_text(&mut open).await;
        serde_json::from_str(&text).map_err(|_| protocol("the reply is not valid"))
    }

    async fn count(&self, request: ModelRequest<'_>) -> Result<Option<u64>, ModelError> {
        let body = Body::new(&self.model, &request)?;
        let request = self.post("/v1/messages/count_tokens", &body)?;
        Ok(self.read_json(request).await?["input_tokens"].as_u64())
    }

    async fn stream(
        &self,
        request: ModelRequest<'_>,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<Completion, ModelError> {
        let started = Instant::now();
        let mut body = Body::new(&self.model, &request)?;
        body.max_tokens = Some(request.max_output);
        body.stream = Some(true);
        // The API puts the cache mark on the last block itself, so no block is changed by us.
        body.cache_control = Some(json!({ "type": "ephemeral" }));
        let mut open = stream::send(self.post("/v1/messages", &body)?, self.limits).await?;
        check(&mut open).await?;

        let mut events = Events::new(open);
        let mut answer = Answer::default();
        loop {
            for data in events.next().await? {
                if answer.add(&data, started, on_event)? {
                    return answer.finish(started);
                }
            }
        }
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

/// Only these names of errors are repeated to the user; the rest of a reply is foreign text.
const ERROR_TYPES: [&str; 6] =
    ["invalid_request_error", "not_found_error", "billing_error", "permission_error", "api_error", "overloaded_error"];

async fn check(open: &mut Open) -> Result<(), ModelError> {
    let status = open.response.status().as_u16();
    if status == 200 {
        return Ok(());
    }
    let retry_after_s = stream::retry_after(&open.response);
    Err(match status {
        401 | 403 => ModelError::Unauthorized,
        429 | 529 => ModelError::Busy { retry_after_s },
        413 => ModelError::ContextTooLong,
        300..=399 => protocol("the server tried to redirect, which is not followed"),
        500.. => ModelError::Unreachable(format!("the provider has a problem, status {status}")),
        _ => {
            let body: Value = serde_json::from_str(&stream::body_text(open).await).unwrap_or_default();
            if is_too_long(&body["error"]) {
                ModelError::ContextTooLong
            } else {
                let kind = ERROR_TYPES.iter().find(|kind| body["error"]["type"] == **kind).unwrap_or(&"");
                // Not `Protocol`: a refused request says nothing about the model, and the exam
                // must not count it against it.
                let text = format!("the provider refused the request, status {status} {kind}");
                ModelError::Unreachable(text.trim_end().to_owned())
            }
        }
    })
}

fn is_too_long(error: &Value) -> bool {
    error["message"].as_str().is_some_and(|message| message.contains("prompt is too long"))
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

impl<'a> Body<'a> {
    fn new(model: &'a str, request: &ModelRequest<'a>) -> Result<Self, ModelError> {
        let tools = request
            .tools
            .iter()
            .map(|tool| {
                // Without eager streaming a long value arrives in one piece after a long silence,
                // which looks like a stuck model. Pahreba checks the arguments itself.
                json!({ "name": tool.name, "description": tool.description, "input_schema": tool.schema,
                    "eager_input_streaming": true })
            })
            .collect();
        let mut messages = Vec::new();
        for message in request.messages {
            let content = content(message)?;
            if !content.is_empty() {
                let role = if message.role == Role::User { "user" } else { "assistant" };
                messages.push(Turn { role, content });
            }
        }
        Ok(Self { model, max_tokens: None, system: request.system, tools, messages, stream: None, cache_control: None })
    }
}

fn content(message: &Message) -> Result<Vec<Box<RawValue>>, ModelError> {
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
                if provider == PROVIDER {
                    let raw = RawValue::from_string(raw_json.clone());
                    out.push(raw.map_err(|_| protocol("a saved block of the conversation is damaged"))?);
                }
                continue;
            }
        };
        let raw = serde_json::value::to_raw_value(&value).map_err(|_| protocol("the request could not be written"))?;
        out.push(raw);
    }
    Ok(out)
}

/// The API takes only an object here. Arguments the model got wrong are shown to it as text.
fn input(args_json: &str) -> Value {
    match serde_json::from_str::<Value>(args_json) {
        Ok(value) if value.is_object() => value,
        _ => json!({ "INVALID_JSON": args_json }),
    }
}
