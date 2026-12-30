//! Chat completions as spoken by llama-server.

use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};
use vatra_contracts::{
    Block, Completion, Figure, Locality, Message, Model, ModelError, ModelFuture, ModelInfo, ModelRequest, Role, Stop,
    StreamEvent, Timing, Usage,
};

use crate::sse::Lines;

const FIRST_BYTE: Duration = Duration::from_secs(120);
const BETWEEN_CHUNKS: Duration = Duration::from_secs(60);
/// The port in older llama-server versions and the current default.
const LOCAL_PORTS: [u16; 2] = [8080, 9931];

#[derive(Debug)]
pub struct OpenAiChat {
    client: reqwest::Client,
    base: String,
}

/// Looks for a running llama-server on this computer.
pub async fn find_local() -> Option<OpenAiChat> {
    for port in LOCAL_PORTS {
        let Ok(model) = OpenAiChat::local(port) else { continue };
        if model.info().await.is_ok() {
            return Some(model);
        }
    }
    None
}

impl OpenAiChat {
    /// An engine on this computer.
    ///
    /// # Errors
    /// When the HTTP client cannot be set up.
    pub fn local(port: u16) -> Result<Self, ModelError> {
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .connect_timeout(Duration::from_millis(500))
            .build()
            .map_err(unreachable)?;
        Ok(Self { client, base: format!("http://127.0.0.1:{port}") })
    }

    async fn load_info(&self) -> Result<ModelInfo, ModelError> {
        let request = self.client.get(format!("{}/v1/models", self.base)).timeout(Duration::from_secs(5));
        let response = request.send().await.map_err(unreachable)?;
        if response.status().as_u16() == 503 {
            return Err(ModelError::Loading);
        }
        let list: Value = read_json(response).await?;
        let model = &list["data"][0];
        let id = model["id"].as_str().ok_or_else(|| ModelError::Protocol("no model is loaded".to_owned()))?;
        Ok(ModelInfo {
            provider: "llama-server".to_owned(),
            id: id.to_owned(),
            context_tokens: model["meta"]["n_ctx"].as_u64(),
            locality: Locality::ThisComputer,
        })
    }

    async fn stream(
        &self,
        request: ModelRequest<'_>,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<Completion, ModelError> {
        let started = Instant::now();
        let mut body = to_body(&request);
        body["stream"] = json!(true);
        body["stream_options"] = json!({ "include_usage": true });
        let send = self
            .client
            .post(format!("{}/v1/chat/completions", self.base))
            .header("content-type", "application/json")
            .body(body.to_string())
            .send();
        let mut response =
            tokio::time::timeout(FIRST_BYTE, send).await.map_err(|_| ModelError::Stuck)?.map_err(unreachable)?;
        match response.status().as_u16() {
            200 => {}
            503 => return Err(ModelError::Loading),
            401 | 403 => return Err(ModelError::Unauthorized),
            429 => return Err(ModelError::Busy { retry_after_s: None }),
            status => {
                let text = response.text().await.unwrap_or_default();
                return Err(if text.contains("exceed_context_size_error") {
                    ModelError::ContextTooLong
                } else {
                    ModelError::Protocol(format!("status {status}"))
                });
            }
        }

        let mut lines = Lines::default();
        let mut answer = Answer::default();
        loop {
            let chunk = tokio::time::timeout(BETWEEN_CHUNKS, response.chunk()).await.map_err(|_| ModelError::Stuck)?;
            let Some(chunk) = chunk.map_err(|_| ModelError::Interrupted)? else { return Err(ModelError::Interrupted) };
            let events = lines.push(&chunk).map_err(|_| ModelError::Protocol("a line is too long".to_owned()))?;
            for data in events {
                if data == "[DONE]" {
                    return answer.finish(started);
                }
                let part: Part =
                    serde_json::from_str(&data).map_err(|error| ModelError::Protocol(error.to_string()))?;
                answer.add(part, started, on_event)?;
            }
        }
    }
}

impl Model for OpenAiChat {
    fn info(&self) -> ModelFuture<'_, ModelInfo> {
        Box::pin(self.load_info())
    }

    fn count_tokens<'a>(&'a self, request: ModelRequest<'a>) -> ModelFuture<'a, Option<u64>> {
        Box::pin(async move {
            let url = format!("{}/v1/chat/completions/input_tokens", self.base);
            let body = to_body(&request).to_string();
            let request = self.client.post(url).header("content-type", "application/json").body(body);
            let response = request.timeout(Duration::from_secs(30)).send().await.map_err(unreachable)?;
            if !response.status().is_success() {
                return Ok(None);
            }
            Ok(read_json(response).await?["input_tokens"].as_u64())
        })
    }

    fn complete<'a>(
        &'a self,
        request: ModelRequest<'a>,
        on_event: &'a mut dyn FnMut(StreamEvent),
    ) -> ModelFuture<'a, Completion> {
        Box::pin(self.stream(request, on_event))
    }
}

fn unreachable(error: reqwest::Error) -> ModelError {
    ModelError::Unreachable(error.without_url().to_string())
}

async fn read_json(response: reqwest::Response) -> Result<Value, ModelError> {
    let text = response.text().await.map_err(|_| ModelError::Interrupted)?;
    serde_json::from_str(&text).map_err(|error| ModelError::Protocol(error.to_string()))
}

fn to_body(request: &ModelRequest<'_>) -> Value {
    let mut messages = vec![json!({ "role": "system", "content": request.system })];
    request.messages.iter().for_each(|message| add_message(&mut messages, message));
    let tools: Vec<Value> = request
        .tools
        .iter()
        .map(|tool| {
            json!({ "type": "function", "function": {
                "name": tool.name, "description": tool.description, "parameters": tool.schema } })
        })
        .collect();
    let mut body = json!({ "messages": messages, "max_tokens": request.max_output });
    if !tools.is_empty() {
        body["tools"] = json!(tools);
    }
    body
}

fn add_message(out: &mut Vec<Value>, message: &Message) {
    let mut text = String::new();
    let mut calls = Vec::new();
    for block in &message.blocks {
        match block {
            Block::Text { text: part } => text.push_str(part),
            Block::ToolCall { id, name, args_json } => calls.push(json!({
                "id": id, "type": "function", "function": { "name": name, "arguments": args_json } })),
            Block::ToolResult { call_id, content, .. } => {
                out.push(json!({ "role": "tool", "tool_call_id": call_id, "content": content }));
            }
            Block::Opaque { .. } => {}
        }
    }
    if text.is_empty() && calls.is_empty() {
        return;
    }
    let role = if message.role == Role::User { "user" } else { "assistant" };
    let mut value = json!({ "role": role, "content": text });
    if !calls.is_empty() {
        value["tool_calls"] = json!(calls);
    }
    out.push(value);
}

#[derive(Deserialize)]
struct Part {
    #[serde(default)]
    choices: Vec<Choice>,
    usage: Option<Value>,
    timings: Option<Value>,
    error: Option<Value>,
}

#[derive(Deserialize)]
struct Choice {
    #[serde(default)]
    delta: Delta,
    finish_reason: Option<String>,
}

#[derive(Default, Deserialize)]
struct Delta {
    content: Option<String>,
    reasoning_content: Option<String>,
    #[serde(default)]
    tool_calls: Vec<CallDelta>,
}

#[derive(Deserialize)]
struct CallDelta {
    index: usize,
    id: Option<String>,
    #[serde(default)]
    function: FunctionDelta,
}

#[derive(Default, Deserialize)]
struct FunctionDelta {
    name: Option<String>,
    arguments: Option<String>,
}

const MAX_CALLS: usize = 32;

#[derive(Default)]
struct Answer {
    text: String,
    calls: Vec<(String, String, String)>,
    stop: Option<Stop>,
    usage: Option<Usage>,
    tokens_per_second: Option<f64>,
    first_token_ms: Option<u64>,
}

fn millis(since: Instant) -> u64 {
    u64::try_from(since.elapsed().as_millis()).unwrap_or(u64::MAX)
}

impl Answer {
    fn add(&mut self, part: Part, started: Instant, on_event: &mut dyn FnMut(StreamEvent)) -> Result<(), ModelError> {
        if part.error.is_some() {
            return Err(ModelError::Interrupted);
        }
        if let Some(usage) = part.usage {
            let cached = usage["prompt_tokens_details"]["cached_tokens"].as_u64().unwrap_or(0);
            self.usage = Some(Usage {
                input: usage["prompt_tokens"].as_u64().unwrap_or(0).saturating_sub(cached),
                cache_read: cached,
                cache_write: 0,
                output: usage["completion_tokens"].as_u64().unwrap_or(0),
            });
        }
        if let Some(timings) = part.timings {
            self.tokens_per_second = timings["predicted_per_second"].as_f64();
        }
        for choice in part.choices {
            if self.first_token_ms.is_none() {
                self.first_token_ms = Some(millis(started));
            }
            if let Some(text) = choice.delta.reasoning_content {
                on_event(StreamEvent::Thinking(text));
            }
            if let Some(text) = choice.delta.content.filter(|text| !text.is_empty()) {
                self.text.push_str(&text);
                on_event(StreamEvent::Text(text));
            }
            for call in choice.delta.tool_calls {
                self.add_call(call, on_event)?;
            }
            if let Some(reason) = choice.finish_reason {
                self.stop = Some(match reason.as_str() {
                    "stop" => Stop::EndTurn,
                    "tool_calls" => Stop::ToolUse,
                    "length" => Stop::MaxOutput,
                    _ => Stop::Other(reason),
                });
            }
        }
        Ok(())
    }

    fn add_call(&mut self, delta: CallDelta, on_event: &mut dyn FnMut(StreamEvent)) -> Result<(), ModelError> {
        if delta.index > self.calls.len() || delta.index >= MAX_CALLS {
            return Err(ModelError::Protocol("tool calls are out of order".to_owned()));
        }
        if delta.index == self.calls.len() {
            let name = delta.function.name.clone().unwrap_or_default();
            on_event(StreamEvent::ToolCallStarted { name });
            self.calls.push(Default::default());
        }
        let call = &mut self.calls[delta.index];
        if let Some(id) = delta.id {
            call.0 = id;
        }
        if let Some(name) = delta.function.name {
            call.1.push_str(&name);
        }
        if let Some(arguments) = delta.function.arguments {
            call.2.push_str(&arguments);
        }
        Ok(())
    }

    fn finish(self, started: Instant) -> Result<Completion, ModelError> {
        let stop = self.stop.ok_or(ModelError::Interrupted)?;
        let mut blocks = Vec::new();
        if !self.text.is_empty() {
            blocks.push(Block::Text { text: self.text });
        }
        for (id, name, args_json) in self.calls {
            blocks.push(Block::ToolCall { id, name, args_json });
        }
        let wall_ms = millis(started);
        Ok(Completion {
            blocks,
            stop,
            usage: self.usage,
            timing: Timing {
                wall_ms,
                first_token_ms: self.first_token_ms.unwrap_or(wall_ms),
                tokens_per_second: self
                    .tokens_per_second
                    .map_or(Figure::NotAvailable, |value| Figure::ReportedByEngine { value }),
            },
        })
    }
}
