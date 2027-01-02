//! The Responses API of OpenAI, checked against developers.openai.com on 2027-01-02.
//!
//! Nothing is stored at the provider (`store: false`), so every request carries the whole conversation.
//! The encrypted thinking of a model goes back exactly as it came.

use std::time::Instant;

use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json, value::RawValue};
use stayput_contracts::{
    Block, Completion, Model, ModelError, ModelFuture, ModelInfo, ModelRequest, Role, Stop, StreamEvent, Timing, Usage,
};

use crate::{
    cloud::{Endpoint, mid_stream, raw, room},
    marks::{self, Kept},
    metering,
    stream::{Events, Tail, protocol},
};

const MAX_ITEMS: usize = 256;

#[derive(Debug)]
pub(crate) struct Responses {
    pub endpoint: Endpoint,
    model: String,
}

impl Responses {
    pub fn new(endpoint: Endpoint, model: &str) -> Self {
        Self { endpoint, model: model.to_owned() }
    }

    async fn load_info(&self) -> Result<ModelInfo, ModelError> {
        // This also finds out whether the key and the model are good.
        let request = self.endpoint.request(Method::GET, &format!("/v1/models/{}", self.model));
        self.endpoint.read_json(request).await?;
        // The API does not tell the size. This much fits into every model in its documentation, save
        // the small ones, and more costs double.
        let small = ["spark", "gpt-4", "oss"].iter().any(|word| self.model.contains(word));
        Ok(self.endpoint.info(&self.model, Some(if small { 128_000 } else { 272_000 })))
    }

    async fn count(&self, request: ModelRequest<'_>) -> Result<Option<u64>, ModelError> {
        let request = self.endpoint.post("/v1/responses/input_tokens", &self.body(&request)?)?;
        Ok(self.endpoint.read_json(request).await?["input_tokens"].as_u64())
    }

    async fn stream(
        &self,
        request: ModelRequest<'_>,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<Completion, ModelError> {
        let started = Instant::now();
        let mut body = self.body(&request)?;
        body.max_output_tokens = Some(room(request.max_output));
        body.store = Some(false);
        body.stream = Some(true);
        let request = self.endpoint.post("/v1/responses", &body)?;
        let mut events = Events::new(self.endpoint.open(request).await?);
        let mut answer = Answer::new(self.endpoint.provider);
        loop {
            for data in events.next().await? {
                if let Some(stop) = answer.add(&data, started, on_event)? {
                    return Ok(answer.finish(stop, started));
                }
            }
        }
    }

    fn body<'a>(&'a self, request: &ModelRequest<'a>) -> Result<Body<'a>, ModelError> {
        let tools = request
            .tools
            .iter()
            .map(|tool| {
                // Strict mode would change the schema. Stayput checks the arguments itself.
                json!({ "type": "function", "name": tool.name, "description": tool.description,
                    "parameters": tool.schema, "strict": false })
            })
            .collect();
        Ok(Body {
            model: &self.model,
            instructions: request.system,
            tools,
            input: input(request, self.endpoint.provider)?,
            max_output_tokens: None,
            store: None,
            stream: None,
        })
    }
}

impl Model for Responses {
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

#[derive(Serialize)]
struct Body<'a> {
    model: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    instructions: &'a str,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tools: Vec<Value>,
    input: Vec<Box<RawValue>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_output_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    store: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stream: Option<bool>,
}

fn input(request: &ModelRequest<'_>, own: &str) -> Result<Vec<Box<RawValue>>, ModelError> {
    let mut out = Vec::new();
    for message in request.messages {
        let role = if message.role == Role::User { "user" } else { "assistant" };
        let mut waiting = Map::new();
        for block in &message.blocks {
            let mut item = match block {
                Block::Text { text } if text.is_empty() => continue,
                Block::Text { text } => json!({ "role": role, "content": text }),
                Block::ToolCall { id, name, args_json } => {
                    json!({ "type": "function_call", "call_id": id, "name": name, "arguments": args_json })
                }
                Block::ToolResult { call_id, content, .. } => {
                    json!({ "type": "function_call_output", "call_id": call_id, "output": content })
                }
                Block::Opaque { provider, .. } if provider != own => continue,
                Block::Opaque { raw_json, .. } => {
                    match marks::read(raw_json)? {
                        Kept::Next(fields) => waiting = fields,
                        Kept::Whole => out.push(raw(raw_json)?),
                    }
                    continue;
                }
            };
            marks::join(&mut item, &mut waiting);
            out.push(raw(&item.to_string())?);
        }
    }
    Ok(out)
}

#[derive(Deserialize)]
struct Event {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    delta: Value,
    item: Option<Box<RawValue>>,
    #[serde(default)]
    response: Value,
    #[serde(default)]
    error: Value,
    #[serde(default)]
    code: Value,
}

#[derive(Default)]
struct Answer {
    provider: &'static str,
    blocks: Vec<Block>,
    items: usize,
    calls: bool,
    refused: bool,
    usage: Option<Usage>,
    first_token_ms: Option<u64>,
    tail: Tail,
}

impl Answer {
    fn new(provider: &'static str) -> Self {
        Self { provider, ..Self::default() }
    }

    /// Returns why the answer ended when it is complete.
    fn add(
        &mut self,
        data: &str,
        started: Instant,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<Option<Stop>, ModelError> {
        // Not in the documentation of this API, but some servers behind it end like this.
        if data == "[DONE]" {
            return Err(ModelError::Interrupted);
        }
        let event: Event = serde_json::from_str(data).map_err(|_| protocol("an event is not valid"))?;
        match event.kind.as_str() {
            "response.output_item.added" => {
                let item = parse(event.item.as_deref())?;
                if item["type"] == "function_call" {
                    let name = item["name"].as_str().unwrap_or_default().to_owned();
                    on_event(StreamEvent::ToolCallStarted { name });
                }
            }
            "response.output_text.delta" | "response.refusal.delta" => {
                self.show(&event.delta, started, StreamEvent::Text, on_event)?;
            }
            "response.reasoning_summary_text.delta" | "response.reasoning_text.delta" => {
                self.show(&event.delta, started, StreamEvent::Thinking, on_event)?;
            }
            "response.function_call_arguments.delta" => {
                self.first_token_ms.get_or_insert_with(|| metering::millis(started));
                self.tail.push(event.delta.as_str().unwrap_or_default())?;
            }
            "response.output_item.done" => self.item(event.item.as_deref())?,
            "response.completed" => {
                self.count(&event.response["usage"]);
                return Ok(Some(match (self.calls, self.refused) {
                    (true, _) => Stop::ToolUse,
                    (_, true) => Stop::Refusal,
                    _ => Stop::EndTurn,
                }));
            }
            "response.incomplete" => {
                self.count(&event.response["usage"]);
                return Ok(Some(match event.response["incomplete_details"]["reason"].as_str() {
                    Some("max_output_tokens") => Stop::MaxOutput,
                    Some("content_filter") => Stop::Refusal,
                    _ => return Err(ModelError::Interrupted),
                }));
            }
            "response.failed" => return Err(mid_stream(&event.response["error"])),
            "error" if event.error.is_object() => return Err(mid_stream(&event.error)),
            "error" => return Err(mid_stream(&json!({ "code": event.code }))),
            // Kinds that say nothing new, and kinds added later.
            _ => {}
        }
        Ok(None)
    }

    fn show(
        &mut self,
        delta: &Value,
        started: Instant,
        event: fn(String) -> StreamEvent,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<(), ModelError> {
        let text = delta.as_str().unwrap_or_default();
        if !text.is_empty() {
            self.first_token_ms.get_or_insert_with(|| metering::millis(started));
            self.tail.push(text)?;
            on_event(event(text.to_owned()));
        }
        Ok(())
    }

    fn count(&mut self, usage: &Value) {
        if !usage.is_object() {
            return;
        }
        let number = |value: &Value| value.as_u64().unwrap_or(0);
        let details = &usage["input_tokens_details"];
        let (cache_read, cache_write) = (number(&details["cached_tokens"]), number(&details["cache_write_tokens"]));
        self.usage = Some(Usage {
            input: number(&usage["input_tokens"]).saturating_sub(cache_read + cache_write),
            cache_read,
            cache_write,
            output: number(&usage["output_tokens"]),
        });
    }

    /// A finished item. It holds everything that came in pieces before.
    fn item(&mut self, sent: Option<&RawValue>) -> Result<(), ModelError> {
        let item = parse(sent)?;
        self.items += 1;
        if self.items > MAX_ITEMS {
            return Err(protocol("the answer has too many parts"));
        }
        match item["type"].as_str() {
            Some("message") => {
                let mut text = String::new();
                for part in item["content"].as_array().into_iter().flatten() {
                    self.refused |= part["type"] == "refusal";
                    text.push_str(part["text"].as_str().or_else(|| part["refusal"].as_str()).unwrap_or_default());
                }
                if !text.is_empty() {
                    let phase = item["phase"].as_str().map(|phase| ("phase".to_owned(), json!(phase)));
                    self.blocks.extend(marks::for_next(self.provider, phase.into_iter().collect()));
                    self.blocks.push(Block::Text { text });
                }
            }
            Some("function_call") => {
                let field = |name: &str| {
                    let value = item[name].as_str().filter(|value| !value.is_empty());
                    value.map(str::to_owned).ok_or_else(|| protocol("a tool call has no id or name"))
                };
                let args_json = item["arguments"].as_str().unwrap_or_default().to_owned();
                self.blocks.push(Block::ToolCall { id: field("call_id")?, name: field("name")?, args_json });
                self.calls = true;
            }
            _ => {
                let raw_json = sent.map_or_else(String::new, |raw| raw.get().to_owned());
                self.blocks.push(Block::Opaque { provider: self.provider.to_owned(), raw_json });
            }
        }
        Ok(())
    }

    fn finish(self, stop: Stop, started: Instant) -> Completion {
        let mut blocks = self.blocks;
        if stop != Stop::ToolUse {
            // A call counts only when the answer ended to have it run. Thinking without the item it led
            // to is refused by the API, so nothing after the last text is kept.
            let end = blocks.iter().rposition(|block| matches!(block, Block::Text { .. })).map_or(0, |at| at + 1);
            blocks.truncate(end);
            if blocks.iter().any(|block| matches!(block, Block::ToolCall { .. })) {
                blocks.retain(|block| matches!(block, Block::Text { .. }));
            }
        }
        let wall_ms = metering::millis(started);
        let first_token_ms = self.first_token_ms.unwrap_or(wall_ms);
        let tokens_per_second = metering::measured_speed(self.usage.as_ref(), wall_ms, first_token_ms);
        Completion { blocks, stop, usage: self.usage, timing: Timing { wall_ms, first_token_ms, tokens_per_second } }
    }
}

fn parse(item: Option<&RawValue>) -> Result<Value, ModelError> {
    item.and_then(|raw| serde_json::from_str(raw.get()).ok()).ok_or_else(|| protocol("a part of the answer is missing"))
}
