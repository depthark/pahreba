//! The Interactions API of Google, checked against aistudio.google.com/docs on 2027-01-02.
//!
//! Nothing is stored at the provider (`store: false`), so every request carries all steps. Thoughts and
//! signatures go back as they came; the API refuses a conversation without them.

use std::{collections::HashMap, time::Instant};

use reqwest::Method;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use stayput_contracts::{
    Block, Completion, Model, ModelError, ModelFuture, ModelInfo, ModelRequest, Role, Stop, StreamEvent, Timing, Usage,
};

use crate::{
    anthropic::input as arguments,
    cloud::{Endpoint, mid_stream, room},
    marks::{self, Kept},
    metering,
    stream::{Events, Tail, protocol},
};

const MAX_STEPS: usize = 256;

#[derive(Debug)]
pub(crate) struct Interactions {
    pub endpoint: Endpoint,
    model: String,
}

impl Interactions {
    pub fn new(endpoint: Endpoint, model: &str) -> Self {
        Self { endpoint, model: model.to_owned() }
    }

    async fn load_info(&self) -> Result<ModelInfo, ModelError> {
        let request = self.endpoint.request(Method::GET, &format!("/v1beta/models/{}", self.model));
        let reply = self.endpoint.read_json(request).await?;
        Ok(self.endpoint.info(&self.model, reply["inputTokenLimit"].as_u64()))
    }

    async fn stream(
        &self,
        request: ModelRequest<'_>,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<Completion, ModelError> {
        let started = Instant::now();
        let body = self.body(&request)?;
        let request = self.endpoint.post("/v1beta/interactions?alt=sse", &body)?;
        let mut events = Events::new(self.endpoint.open(request).await?);
        let mut answer = Answer::new(self.endpoint.provider);
        loop {
            for data in events.next().await? {
                if let Some(stop) = answer.add(&data, started, on_event)? {
                    return answer.finish(stop, started);
                }
            }
        }
    }

    fn body(&self, request: &ModelRequest<'_>) -> Result<Value, ModelError> {
        let tools: Vec<Value> = request
            .tools
            .iter()
            .map(|tool| {
                json!({ "type": "function", "name": tool.name, "description": tool.description,
                    "parameters": tool.schema })
            })
            .collect();
        let mut body = json!({
            "model": self.model,
            "input": steps(request, self.endpoint.provider)?,
            "generation_config": { "max_output_tokens": room(request.max_output), "thinking_summaries": "auto" },
            "store": false,
            "stream": true,
        });
        if !request.system.is_empty() {
            body["system_instruction"] = json!(request.system);
        }
        if !tools.is_empty() {
            body["tools"] = json!(tools);
        }
        Ok(body)
    }
}

impl Model for Interactions {
    fn info(&self) -> ModelFuture<'_, ModelInfo> {
        Box::pin(self.load_info())
    }

    /// Google counts only requests of its older API.
    fn count_tokens<'a>(&'a self, _: ModelRequest<'a>) -> ModelFuture<'a, Option<u64>> {
        Box::pin(async { Ok(None) })
    }

    fn complete<'a>(
        &'a self,
        request: ModelRequest<'a>,
        on_event: &'a mut dyn FnMut(StreamEvent),
    ) -> ModelFuture<'a, Completion> {
        Box::pin(self.stream(request, on_event))
    }
}

fn steps(request: &ModelRequest<'_>, own: &str) -> Result<Vec<Value>, ModelError> {
    let mut out = Vec::new();
    // A result has to name its tool.
    let mut names: HashMap<&str, &str> = HashMap::new();
    for message in request.messages {
        let text_step = if message.role == Role::User { "user_input" } else { "model_output" };
        let mut waiting = Map::new();
        let mut blocks: Vec<&Block> = message.blocks.iter().collect();
        if message.role == Role::User {
            // Results follow their calls directly.
            blocks.sort_by_key(|block| !matches!(block, Block::ToolResult { .. }));
        }
        for block in blocks {
            let mut step = match block {
                Block::Text { text } if text.is_empty() => continue,
                Block::Text { text } => json!({ "type": text_step, "content": [{ "type": "text", "text": text }] }),
                Block::ToolCall { id, name, args_json } => {
                    names.insert(id, name);
                    json!({ "type": "function_call", "id": id, "name": name, "arguments": arguments(args_json) })
                }
                Block::ToolResult { call_id, content, is_error } => {
                    json!({ "type": "function_result", "call_id": call_id, "is_error": is_error,
                        "name": names.get(call_id.as_str()).copied().unwrap_or_default(),
                        "result": [{ "type": "text", "text": content }] })
                }
                Block::Opaque { provider, .. } if provider != own => continue,
                Block::Opaque { raw_json, .. } => {
                    match marks::read(raw_json)? {
                        Kept::Next(fields) => waiting = fields,
                        Kept::Whole => out.push(
                            serde_json::from_str(raw_json)
                                .map_err(|_| protocol("a saved block of the conversation is damaged"))?,
                        ),
                    }
                    continue;
                }
            };
            marks::join(&mut step, &mut waiting);
            out.push(step);
        }
    }
    Ok(out)
}

#[derive(Deserialize)]
struct Event {
    event_type: String,
    index: Option<usize>,
    #[serde(default)]
    step: Value,
    #[serde(default)]
    delta: Value,
    #[serde(default)]
    interaction: Value,
    #[serde(default)]
    error: Value,
}

struct Step {
    /// As it started, with the pieces of a thought added.
    start: Value,
    text: String,
    args: String,
    signature: String,
    closed: bool,
}

/// How a piece of text is shown.
type Shown = fn(String) -> StreamEvent;

#[derive(Default)]
struct Answer {
    provider: &'static str,
    steps: Vec<Step>,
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
        // Comes after the last event; before it the answer was cut.
        if data == "[DONE]" {
            return Err(ModelError::Interrupted);
        }
        let event: Event = serde_json::from_str(data).map_err(|_| protocol("an event is not valid"))?;
        match event.event_type.as_str() {
            "step.start" => self.start(event, on_event)?,
            "step.delta" => {
                self.first_token_ms.get_or_insert_with(|| metering::millis(started));
                self.delta(event.index, &event.delta, on_event)?;
            }
            "step.stop" => self.step(event.index)?.closed = true,
            "interaction.completed" => {
                self.count(&event.interaction["usage"]);
                return match event.interaction["status"].as_str() {
                    Some("completed") => Ok(Some(Stop::EndTurn)),
                    Some("requires_action") => Ok(Some(Stop::ToolUse)),
                    Some("incomplete") => Ok(Some(Stop::MaxOutput)),
                    _ => Err(ModelError::Interrupted),
                };
            }
            "error" => return Err(mid_stream(&event.error)),
            _ => {}
        }
        Ok(None)
    }

    fn start(&mut self, event: Event, on_event: &mut dyn FnMut(StreamEvent)) -> Result<(), ModelError> {
        if event.index != Some(self.steps.len()) || self.steps.len() >= MAX_STEPS || !event.step.is_object() {
            return Err(protocol("steps are out of order"));
        }
        if event.step["type"] == "function_call" {
            let name = event.step["name"].as_str().unwrap_or_default().to_owned();
            on_event(StreamEvent::ToolCallStarted { name });
        }
        let signature = event.step["signature"].as_str().unwrap_or_default().to_owned();
        let (text, args) = (String::new(), String::new());
        self.steps.push(Step { start: event.step, text, args, signature, closed: false });
        Ok(())
    }

    fn step(&mut self, index: Option<usize>) -> Result<&mut Step, ModelError> {
        index
            .and_then(|index| self.steps.get_mut(index))
            .filter(|step| !step.closed)
            .ok_or_else(|| protocol("a piece belongs to no open step"))
    }

    fn delta(
        &mut self,
        index: Option<usize>,
        delta: &Value,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<(), ModelError> {
        let step = self.step(index)?;
        let piece = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        let (text, event): (String, Option<Shown>) = match delta["type"].as_str() {
            Some("text") => {
                let text = piece(&delta["text"]);
                step.text.push_str(&text);
                (text, Some(StreamEvent::Text))
            }
            Some("arguments_delta") => {
                let args = piece(&delta["arguments"]);
                step.args.push_str(&args);
                (args, None)
            }
            Some("thought_signature") => {
                step.signature.push_str(&piece(&delta["signature"]));
                return Ok(());
            }
            Some("thought_summary") => {
                let content = &delta["content"];
                match &mut step.start["summary"] {
                    Value::Array(parts) => parts.push(content.clone()),
                    empty => *empty = json!([content]),
                }
                (piece(&content["text"]), Some(StreamEvent::Thinking))
            }
            _ => return Err(protocol("a step of an unknown kind could not be kept unchanged")),
        };
        if !text.is_empty() {
            self.tail.push(&text)?;
            if let Some(event) = event {
                on_event(event(text));
            }
        }
        Ok(())
    }

    fn count(&mut self, usage: &Value) {
        if !usage.is_object() {
            return;
        }
        let number = |name: &str| usage[name].as_u64().unwrap_or(0);
        let cache_read = number("total_cached_tokens");
        self.usage = Some(Usage {
            input: number("total_input_tokens").saturating_sub(cache_read),
            cache_read,
            cache_write: 0,
            output: number("total_output_tokens") + number("total_thought_tokens"),
        });
    }

    fn finish(self, stop: Stop, started: Instant) -> Result<Completion, ModelError> {
        let mut blocks = Vec::new();
        for step in self.steps {
            let is_call = step.start["type"] == "function_call";
            // A call counts only when the answer ended to have it run.
            if is_call && stop != Stop::ToolUse {
                continue;
            }
            if !step.closed {
                if stop == Stop::MaxOutput && !step.text.is_empty() {
                    blocks.push(Block::Text { text: step.text });
                    continue;
                }
                return Err(protocol("a step was not finished"));
            }
            blocks.extend(kept(step, self.provider)?);
        }
        let wall_ms = metering::millis(started);
        let first_token_ms = self.first_token_ms.unwrap_or(wall_ms);
        let tokens_per_second = metering::measured_speed(self.usage.as_ref(), wall_ms, first_token_ms);
        let timing = Timing { wall_ms, first_token_ms, tokens_per_second };
        Ok(Completion { blocks, stop, usage: self.usage, timing })
    }
}

fn kept(step: Step, provider: &str) -> Result<Vec<Block>, ModelError> {
    let signature = (!step.signature.is_empty()).then(|| ("signature".to_owned(), json!(step.signature)));
    let block = match step.start["type"].as_str() {
        Some("model_output") if step.text.is_empty() => return Ok(Vec::new()),
        Some("model_output") => Block::Text { text: step.text },
        Some("function_call") => {
            let field = |name: &str| {
                let value = step.start[name].as_str().filter(|value| !value.is_empty());
                value.map(str::to_owned).ok_or_else(|| protocol("a tool call has no id or name"))
            };
            let args_json = if step.args.is_empty() { step.start["arguments"].to_string() } else { step.args };
            Block::ToolCall { id: field("id")?, name: field("name")?, args_json }
        }
        _ => {
            let mut whole = step.start;
            if let Some((name, value)) = signature {
                whole[name] = value;
            }
            return Ok(vec![Block::Opaque { provider: provider.to_owned(), raw_json: whole.to_string() }]);
        }
    };
    Ok(marks::for_next(provider, signature.into_iter().collect()).into_iter().chain([block]).collect())
}
