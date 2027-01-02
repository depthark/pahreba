//! Chat completions as spoken by llama-server, and by OpenCode for most open models.
//!
//! The local engine is on this computer, but any local program can listen on its port, so everything it
//! says is untrusted: texts in errors are fixed, and every part of an answer has a size limit.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use serde_json::{Map, Value, json};
use stayput_contracts::{
    Block, Completion, Figure, Locality, Message, Model, ModelError, ModelFuture, ModelInfo, ModelRequest, Role, Stop,
    StreamEvent, Timing, Usage,
};

use crate::{
    cloud::{Endpoint, mid_stream as cloud_error, room},
    marks::{self, Kept},
    metering,
    stream::{self, Events, Limits, Open, Tail, protocol, unreachable},
};

/// The port of older llama-server versions and the current default.
const LOCAL_PORTS: [u16; 2] = [8080, 9931];
/// Looking for an engine must not delay the start, also when something silent holds the port.
const DISCOVERY: Duration = Duration::from_millis(900);
const MAX_CALLS: usize = 32;
const MAX_NAME: usize = 256;

#[derive(Debug)]
enum Place {
    Here { client: reqwest::Client, base: String },
    Cloud { endpoint: Endpoint, model: String },
}

#[derive(Debug)]
pub struct OpenAiChat {
    place: Place,
    pub(crate) limits: Limits,
}

/// Where an open model puts its thinking, and where it wants it back.
const THINKING: &str = "reasoning_content";

/// Looks for a running llama-server on this computer.
pub async fn find_local() -> Option<OpenAiChat> {
    find_on(LOCAL_PORTS).await
}

/// Both ports are asked at once; the first one wins when both answer.
pub(crate) async fn find_on(ports: [u16; 2]) -> Option<OpenAiChat> {
    let probe = |port| async move {
        let model = OpenAiChat::local(port).ok()?;
        tokio::time::timeout(DISCOVERY, model.info()).await.ok()?.ok()?;
        Some(model)
    };
    let (first, second) = tokio::join!(probe(ports[0]), probe(ports[1]));
    first.or(second)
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
        let base = format!("http://127.0.0.1:{port}");
        Ok(Self { place: Place::Here { client, base }, limits: Limits::default() })
    }

    pub(crate) fn cloud(endpoint: Endpoint, model: &str) -> Self {
        let limits = endpoint.limits;
        Self { place: Place::Cloud { endpoint, model: model.to_owned() }, limits }
    }

    /// The name on opaque blocks. The local engine has none.
    fn provider(&self) -> Option<&'static str> {
        match &self.place {
            Place::Here { .. } => None,
            Place::Cloud { endpoint, .. } => Some(endpoint.provider),
        }
    }

    fn post(&self, path: &str, body: &Value) -> Result<reqwest::RequestBuilder, ModelError> {
        match &self.place {
            Place::Here { client, base } => Ok(client
                .post(format!("{base}{path}"))
                .header("content-type", "application/json")
                .body(body.to_string())),
            Place::Cloud { endpoint, .. } => endpoint.post(path, body),
        }
    }

    async fn load_info(&self) -> Result<ModelInfo, ModelError> {
        let (client, base) = match &self.place {
            Place::Here { client, base } => (client, base),
            Place::Cloud { endpoint, model } => return Ok(endpoint.info(model, None)),
        };
        let request = client.get(format!("{base}/v1/models")).timeout(Duration::from_secs(5));
        let mut open = stream::send(request, self.limits).await?;
        check(&mut open).await?;
        let list = read_json(open).await?;
        let model = &list["data"][0];
        let id = model["id"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| protocol("no model is loaded"))?;
        Ok(ModelInfo {
            provider: "llama-server".to_owned(),
            id: id.to_owned(),
            context_tokens: model["meta"]["n_ctx"].as_u64(),
            locality: Locality::ThisComputer,
        })
    }

    async fn count(&self, request: ModelRequest<'_>) -> Result<Option<u64>, ModelError> {
        if self.provider().is_some() {
            return Ok(None);
        }
        let request = self.post("/v1/chat/completions/input_tokens", &to_body(&request, None)?)?;
        let open = stream::send(request.timeout(Duration::from_secs(30)), self.limits).await?;
        if !open.response.status().is_success() {
            return Ok(None);
        }
        Ok(read_json(open).await?["input_tokens"].as_u64())
    }

    async fn stream(
        &self,
        request: ModelRequest<'_>,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<Completion, ModelError> {
        let started = Instant::now();
        let mut body = to_body(&request, self.provider())?;
        body["stream"] = json!(true);
        body["stream_options"] = json!({ "include_usage": true });
        let open = match &self.place {
            Place::Here { .. } => {
                let mut open = stream::send(self.post("/v1/chat/completions", &body)?, self.limits).await?;
                check(&mut open).await?;
                open
            }
            Place::Cloud { endpoint, model } => {
                body["model"] = json!(model);
                body["max_tokens"] = json!(room(request.max_output));
                endpoint.open(self.post("/v1/chat/completions", &body)?).await?
            }
        };

        let mut events = Events::new(open);
        let mut answer = Answer { provider: self.provider(), ..Answer::default() };
        loop {
            for data in events.next().await? {
                if data == "[DONE]" {
                    return answer.finish(started);
                }
                let part: Part =
                    serde_json::from_str(&data).map_err(|_| protocol("the engine sent data that is not valid"))?;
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

async fn check(open: &mut Open) -> Result<(), ModelError> {
    match open.response.status().as_u16() {
        200 => Ok(()),
        503 => Err(ModelError::Loading),
        401 | 403 => Err(ModelError::Unauthorized),
        429 => Err(ModelError::Busy { retry_after_s: stream::retry_after(&open.response) }),
        status => Err(if stream::body_text(open).await.contains("exceed_context_size_error") {
            ModelError::ContextTooLong
        } else {
            ModelError::Protocol(format!("status {status}"))
        }),
    }
}

async fn read_json(open: Open) -> Result<Value, ModelError> {
    let mut open = open;
    let text = stream::body_text(&mut open).await;
    serde_json::from_str(&text).map_err(|_| protocol("the engine sent data that is not valid"))
}

fn to_body(request: &ModelRequest<'_>, own: Option<&str>) -> Result<Value, ModelError> {
    let mut messages = vec![json!({ "role": "system", "content": request.system })];
    for message in request.messages {
        add_message(&mut messages, message, own)?;
    }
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
    Ok(body)
}

fn add_message(out: &mut Vec<Value>, message: &Message, own: Option<&str>) -> Result<(), ModelError> {
    let mut thinking = Map::new();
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
            Block::Opaque { provider, raw_json } if Some(provider.as_str()) == own => {
                if let Kept::Next(fields) = marks::read(raw_json)? {
                    thinking = fields;
                }
            }
            Block::Opaque { .. } => {}
        }
    }
    if text.is_empty() && calls.is_empty() {
        return Ok(());
    }
    let role = if message.role == Role::User { "user" } else { "assistant" };
    let mut value = json!({ "role": role, "content": text });
    if !calls.is_empty() {
        value["tool_calls"] = json!(calls);
    }
    marks::join(&mut value, &mut thinking);
    out.push(value);
    Ok(())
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
    tool_calls: Option<Vec<CallDelta>>,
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

#[derive(Default)]
struct Call {
    id: String,
    name: String,
    args: String,
}

#[derive(Default)]
struct Answer {
    /// Set for the cloud, where the thinking has to go back with the calls it led to.
    provider: Option<&'static str>,
    thinking: String,
    text: String,
    calls: Vec<Call>,
    stop: Option<Stop>,
    usage: Option<Usage>,
    tokens_per_second: Option<f64>,
    first_token_ms: Option<u64>,
    tail: Tail,
}

/// An error sent in the middle of a stream.
fn mid_stream(error: &Value) -> ModelError {
    match error["type"].as_str() {
        Some("exceed_context_size_error") => ModelError::ContextTooLong,
        Some("unavailable_error") => ModelError::Loading,
        _ => ModelError::Interrupted,
    }
}

impl Answer {
    fn add(&mut self, part: Part, started: Instant, on_event: &mut dyn FnMut(StreamEvent)) -> Result<(), ModelError> {
        if let Some(error) = part.error {
            return Err(if self.provider.is_some() { cloud_error(&error) } else { mid_stream(&error) });
        }
        if let Some(usage) = part.usage.filter(Value::is_object) {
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
            self.add_choice(choice, started, on_event)?;
        }
        Ok(())
    }

    fn add_choice(
        &mut self,
        choice: Choice,
        started: Instant,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<(), ModelError> {
        if self.first_token_ms.is_none() {
            self.first_token_ms = Some(metering::millis(started));
        }
        if let Some(text) = choice.delta.reasoning_content.filter(|text| !text.is_empty()) {
            self.tail.push(&text)?;
            if self.provider.is_some() {
                self.thinking.push_str(&text);
            }
            on_event(StreamEvent::Thinking(text));
        }
        if let Some(text) = choice.delta.content.filter(|text| !text.is_empty()) {
            self.tail.push(&text)?;
            self.text.push_str(&text);
            on_event(StreamEvent::Text(text));
        }
        for call in choice.delta.tool_calls.into_iter().flatten() {
            self.add_call(call, on_event)?;
        }
        if let Some(reason) = choice.finish_reason {
            self.stop = Some(match reason.as_str() {
                "stop" => Stop::EndTurn,
                "tool_calls" => Stop::ToolUse,
                "length" => Stop::MaxOutput,
                _ => Stop::Other(reason.chars().filter(|c| c.is_ascii_lowercase() || *c == '_').take(40).collect()),
            });
        }
        Ok(())
    }

    fn add_call(&mut self, delta: CallDelta, on_event: &mut dyn FnMut(StreamEvent)) -> Result<(), ModelError> {
        if delta.index > self.calls.len() || delta.index >= MAX_CALLS {
            return Err(protocol("tool calls are out of order"));
        }
        if delta.index == self.calls.len() {
            let name = delta.function.name.clone().unwrap_or_default();
            on_event(StreamEvent::ToolCallStarted { name });
            self.calls.push(Call::default());
        }
        let call = &mut self.calls[delta.index];
        if let Some(id) = delta.id {
            call.id = id;
        }
        if let Some(name) = delta.function.name {
            call.name.push_str(&name);
        }
        if let Some(arguments) = delta.function.arguments {
            self.tail.push(&arguments)?;
            call.args.push_str(&arguments);
        }
        if call.id.len() > MAX_NAME || call.name.len() > MAX_NAME {
            return Err(protocol("a tool call has a name that is too long"));
        }
        Ok(())
    }

    fn finish(self, started: Instant) -> Result<Completion, ModelError> {
        let stop = self.stop.ok_or(ModelError::Interrupted)?;
        let mut blocks = Vec::new();
        if let Some(provider) = self.provider.filter(|_| stop == Stop::ToolUse && !self.thinking.is_empty()) {
            let field = Map::from_iter([(THINKING.to_owned(), json!(self.thinking))]);
            blocks.extend(marks::for_next(provider, field));
        }
        if !self.text.is_empty() {
            blocks.push(Block::Text { text: self.text });
        }
        // A call counts only when the answer ended to have it run; a cut one may be half written.
        if stop == Stop::ToolUse {
            add_calls(&mut blocks, self.calls)?;
        }
        let wall_ms = metering::millis(started);
        let first_token_ms = self.first_token_ms.unwrap_or(wall_ms);
        let tokens_per_second = match self.tokens_per_second {
            Some(value) => Figure::ReportedByEngine { value },
            None => metering::measured_speed(self.usage.as_ref(), wall_ms, first_token_ms),
        };
        Ok(Completion {
            blocks,
            stop,
            usage: self.usage,
            timing: Timing { wall_ms, first_token_ms, tokens_per_second },
        })
    }
}

/// Results are matched to calls by id, so an engine that leaves it out or repeats it gets new ones.
fn add_calls(blocks: &mut Vec<Block>, calls: Vec<Call>) -> Result<(), ModelError> {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_nanos());
    let mut seen = Vec::new();
    for (index, call) in calls.into_iter().enumerate() {
        if call.name.is_empty() {
            return Err(protocol("a tool call has no name"));
        }
        let id =
            if call.id.is_empty() || seen.contains(&call.id) { format!("stayput_{stamp:x}_{index}") } else { call.id };
        seen.push(id.clone());
        blocks.push(Block::ToolCall { id, name: call.name, args_json: call.args });
    }
    Ok(())
}
