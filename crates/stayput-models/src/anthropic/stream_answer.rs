//! Puts a streamed answer back together.

use std::time::Instant;

use serde::Deserialize;
use serde_json::{Value, json, value::RawValue};
use stayput_contracts::{Block, Completion, ModelError, Stop, StreamEvent, Timing, Usage};

use super::{PROVIDER, is_too_long};
use crate::{
    metering,
    stream::{Tail, protocol},
};

const MAX_BLOCKS: usize = 256;

#[derive(Deserialize)]
struct Event {
    #[serde(rename = "type")]
    kind: String,
    index: Option<usize>,
    content_block: Option<Box<RawValue>>,
    #[serde(default)]
    delta: Value,
    #[serde(default)]
    message: Value,
    #[serde(default)]
    usage: Value,
    #[serde(default)]
    error: Value,
}

struct Pending {
    /// The block as it started, byte for byte.
    raw: Box<RawValue>,
    start: Value,
    text: String,
    signature: String,
    args: String,
    changed: bool,
    closed: bool,
}

#[derive(Default)]
pub(super) struct Answer {
    blocks: Vec<Pending>,
    stop: Option<Stop>,
    usage: Option<Usage>,
    first_token_ms: Option<u64>,
    tail: Tail,
}

impl Answer {
    /// Returns true when the answer is complete.
    pub fn add(
        &mut self,
        data: &str,
        started: Instant,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<bool, ModelError> {
        let event: Event = serde_json::from_str(data).map_err(|_| protocol("an event is not valid"))?;
        match event.kind.as_str() {
            "message_start" => self.count(&event.message["usage"]),
            "content_block_start" => self.start(event, on_event)?,
            "content_block_delta" => {
                self.first_token_ms.get_or_insert_with(|| metering::millis(started));
                self.delta(event.index, &event.delta, on_event)?;
            }
            "content_block_stop" => self.block(event.index)?.closed = true,
            "message_delta" => {
                if let Some(reason) = event.delta["stop_reason"].as_str() {
                    self.stop = Some(stop(reason));
                }
                self.count(&event.usage);
            }
            "message_stop" => return Ok(true),
            "error" => return Err(error_event(&event.error)),
            // `ping` and kinds added later.
            _ => {}
        }
        Ok(false)
    }

    /// Numbers in later events are totals, so they replace earlier ones.
    fn count(&mut self, usage: &Value) {
        if !usage.is_object() {
            return;
        }
        let total = self.usage.get_or_insert_default();
        for (field, name) in [
            (&mut total.input, "input_tokens"),
            (&mut total.cache_read, "cache_read_input_tokens"),
            (&mut total.cache_write, "cache_creation_input_tokens"),
            (&mut total.output, "output_tokens"),
        ] {
            if let Some(value) = usage[name].as_u64() {
                *field = value;
            }
        }
    }

    fn start(&mut self, event: Event, on_event: &mut dyn FnMut(StreamEvent)) -> Result<(), ModelError> {
        let index = event.index.filter(|index| *index == self.blocks.len() && *index < MAX_BLOCKS);
        let (Some(_), Some(raw)) = (index, event.content_block) else {
            return Err(protocol("blocks are out of order"));
        };
        let start: Value = serde_json::from_str(raw.get()).map_err(|_| protocol("a block is not valid"))?;
        if start["type"] == "tool_use" {
            let name = start["name"].as_str().unwrap_or_default().to_owned();
            on_event(StreamEvent::ToolCallStarted { name });
        }
        let text = start["text"].as_str().or_else(|| start["thinking"].as_str()).unwrap_or_default().to_owned();
        let signature = start["signature"].as_str().unwrap_or_default().to_owned();
        self.blocks.push(Pending { raw, start, text, signature, args: String::new(), changed: false, closed: false });
        Ok(())
    }

    fn block(&mut self, index: Option<usize>) -> Result<&mut Pending, ModelError> {
        index
            .and_then(|index| self.blocks.get_mut(index))
            .filter(|block| !block.closed)
            .ok_or_else(|| protocol("a piece belongs to no open block"))
    }

    fn delta(
        &mut self,
        index: Option<usize>,
        delta: &Value,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<(), ModelError> {
        let block = self.block(index)?;
        let kind = block.start["type"].as_str().unwrap_or_default().to_owned();
        let piece = |name: &str| delta[name].as_str().unwrap_or_default().to_owned();
        let shown = match (kind.as_str(), delta["type"].as_str().unwrap_or_default()) {
            ("text", "text_delta") => {
                let text = piece("text");
                block.text.push_str(&text);
                (!text.is_empty()).then_some((text.clone(), Some(StreamEvent::Text(text))))
            }
            ("thinking", "thinking_delta") => {
                let text = piece("thinking");
                block.text.push_str(&text);
                block.changed = true;
                (!text.is_empty()).then_some((text.clone(), Some(StreamEvent::Thinking(text))))
            }
            ("thinking", "signature_delta") => {
                block.signature.push_str(&piece("signature"));
                block.changed = true;
                None
            }
            ("tool_use", "input_json_delta") => {
                let args = piece("partial_json");
                block.args.push_str(&args);
                Some((args, None))
            }
            // Stayput does not keep these parts of text and tool calls.
            ("text" | "tool_use", _) => None,
            // A block that must go back unchanged cannot be rebuilt from parts we do not know.
            _ => return Err(protocol("a block of an unknown kind could not be kept unchanged")),
        };
        if let Some((text, event)) = shown {
            self.tail.push(&text)?;
            if let Some(event) = event {
                on_event(event);
            }
        }
        Ok(())
    }

    pub fn finish(self, started: Instant) -> Result<Completion, ModelError> {
        let stop = self.stop.ok_or(ModelError::Interrupted)?;
        let mut blocks = Vec::new();
        for block in self.blocks {
            // A call counts only when the answer ended to have it run.
            let is_call = block.start["type"] == "tool_use";
            if is_call && stop != Stop::ToolUse {
                continue;
            }
            if !block.closed {
                return Err(protocol("a block was not finished"));
            }
            blocks.extend(finished(block)?);
        }
        let wall_ms = metering::millis(started);
        let first_token_ms = self.first_token_ms.unwrap_or(wall_ms);
        let tokens_per_second = metering::measured_speed(self.usage.as_ref(), wall_ms, first_token_ms);
        Ok(Completion {
            blocks,
            stop,
            usage: self.usage,
            timing: Timing { wall_ms, first_token_ms, tokens_per_second },
        })
    }
}

fn finished(block: Pending) -> Result<Option<Block>, ModelError> {
    let field = |name: &str| {
        let value = block.start[name].as_str().filter(|value| !value.is_empty());
        value.map(str::to_owned).ok_or_else(|| protocol("a tool call has no id or name"))
    };
    let opaque = |raw_json: String| Block::Opaque { provider: PROVIDER.to_owned(), raw_json };
    Ok(match block.start["type"].as_str() {
        Some("text") => (!block.text.is_empty()).then_some(Block::Text { text: block.text }),
        Some("tool_use") => {
            let args_json = if block.args.is_empty() { block.start["input"].to_string() } else { block.args };
            Some(Block::ToolCall { id: field("id")?, name: field("name")?, args_json })
        }
        _ if block.changed => {
            let mut value = block.start;
            value["thinking"] = json!(block.text);
            value["signature"] = json!(block.signature);
            Some(opaque(value.to_string()))
        }
        _ => Some(opaque(block.raw.get().to_owned())),
    })
}

fn stop(reason: &str) -> Stop {
    match reason {
        "end_turn" => Stop::EndTurn,
        "tool_use" => Stop::ToolUse,
        "max_tokens" => Stop::MaxOutput,
        "refusal" => Stop::Refusal,
        other => Stop::Other(other.chars().filter(|c| c.is_ascii_lowercase() || *c == '_').take(40).collect()),
    }
}

fn error_event(error: &Value) -> ModelError {
    match error["type"].as_str() {
        Some("overloaded_error" | "rate_limit_error") => ModelError::Busy { retry_after_s: None },
        Some("authentication_error" | "permission_error") => ModelError::Unauthorized,
        Some("request_too_large") => ModelError::ContextTooLong,
        _ if is_too_long(error) => ModelError::ContextTooLong,
        _ => ModelError::Interrupted,
    }
}
