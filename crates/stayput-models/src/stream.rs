//! What all adapters share: time limits, reading a streamed answer and noticing a stuck model.
//! A stuck request is ended by returning an error, which drops the response and the connection.

use std::time::Duration;

use reqwest::{RequestBuilder, Response};
use stayput_contracts::ModelError;
use tokio::time::{Instant, timeout_at};

use crate::sse::Lines;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Limits {
    pub first_byte: Duration,
    pub between_chunks: Duration,
    /// For the whole answer, however steadily it arrives.
    pub turn: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            first_byte: Duration::from_secs(120),
            between_chunks: Duration::from_secs(60),
            turn: Duration::from_secs(900),
        }
    }
}

impl Limits {
    /// Models in the cloud think for minutes, and some providers say nothing meanwhile.
    pub fn cloud() -> Self {
        Self { first_byte: Duration::from_secs(300), between_chunks: Duration::from_secs(300), ..Self::default() }
    }
}

/// An answer larger than this is not real, and keeping it would fill the memory.
const MAX_ANSWER_BYTES: usize = 32 * 1024 * 1024;
/// The list of OpenCode has 190 kB.
const MAX_REPLY_BYTES: usize = 8 * 1024 * 1024;
const MAX_ERROR_BYTES: usize = 64 * 1024;

/// A request that has been answered with headers.
pub(crate) struct Open {
    pub response: Response,
    limits: Limits,
    first_byte: Instant,
    turn: Instant,
}

pub(crate) async fn send(request: RequestBuilder, limits: Limits) -> Result<Open, ModelError> {
    let now = Instant::now();
    let first_byte = now + limits.first_byte;
    let turn = now + limits.turn;
    let response =
        timeout_at(first_byte.min(turn), request.send()).await.map_err(|_| ModelError::Stuck)?.map_err(unreachable)?;
    Ok(Open { response, limits, first_byte, turn })
}

pub(crate) struct Events {
    open: Open,
    lines: Lines,
    received: usize,
}

impl Events {
    pub fn new(open: Open) -> Self {
        Self { open, lines: Lines::default(), received: 0 }
    }

    /// The data lines of the next piece. The end of the stream is an error: a finished answer is
    /// recognised by the adapter before it asks for more.
    pub async fn next(&mut self) -> Result<Vec<String>, ModelError> {
        let open = &mut self.open;
        let idle = if self.received == 0 { open.first_byte } else { Instant::now() + open.limits.between_chunks };
        let chunk = timeout_at(idle.min(open.turn), open.response.chunk()).await.map_err(|_| ModelError::Stuck)?;
        let Some(chunk) = chunk.map_err(|_| ModelError::Interrupted)? else { return Err(ModelError::Interrupted) };
        self.received += chunk.len();
        if self.received > MAX_ANSWER_BYTES {
            return Err(protocol("the answer is too large"));
        }
        self.lines.push(&chunk).map_err(|_| protocol("a line is too long"))
    }
}

/// The whole text of a reply such as a list of models, which may be long.
pub(crate) async fn long_text(open: &mut Open) -> Result<String, ModelError> {
    let mut body = Vec::new();
    while let Some(chunk) = timeout_at(open.turn, open.response.chunk())
        .await
        .map_err(|_| ModelError::Stuck)?
        .map_err(|_| ModelError::Interrupted)?
    {
        body.extend_from_slice(&chunk);
        if body.len() > MAX_REPLY_BYTES {
            return Err(protocol("the reply is too large"));
        }
    }
    Ok(String::from_utf8_lossy(&body).into_owned())
}

/// The text of a short reply, cut to a sane size. It is foreign text: match on it, never repeat it.
pub(crate) async fn body_text(open: &mut Open) -> String {
    let deadline = (Instant::now() + Duration::from_secs(5)).min(open.turn);
    let mut body = Vec::new();
    while body.len() < MAX_ERROR_BYTES {
        match timeout_at(deadline, open.response.chunk()).await {
            Ok(Ok(Some(chunk))) => body.extend_from_slice(&chunk),
            _ => break,
        }
    }
    String::from_utf8_lossy(&body).into_owned()
}

pub(crate) fn retry_after(response: &Response) -> Option<u64> {
    response.headers().get("retry-after")?.to_str().ok()?.trim().parse().ok()
}

/// Without the address: it says nothing the user needs, and errors must stay free of request data.
pub(crate) fn unreachable(error: reqwest::Error) -> ModelError {
    ModelError::Unreachable(error.without_url().to_string())
}

/// Messages are fixed texts. Parser messages quote what the server sent, which may be anything.
pub(crate) fn protocol(message: &str) -> ModelError {
    ModelError::Protocol(message.to_owned())
}

/// The longest repeating unit that is looked for.
const MAX_PERIOD: usize = 400;
/// This much of the end must repeat, and at least ten times, so that rulers and tables pass.
const MIN_REPEATED: usize = 2000;
const KEPT: usize = 10 * MAX_PERIOD;
const CHECK_EVERY: usize = 256;

/// Notices a model that writes the same thing again and again.
#[derive(Default)]
pub(crate) struct Tail {
    bytes: Vec<u8>,
    unchecked: usize,
}

impl Tail {
    pub fn push(&mut self, text: &str) -> Result<(), ModelError> {
        // Small steps, so that the result does not depend on how the text was cut into pieces.
        for piece in text.as_bytes().chunks(CHECK_EVERY) {
            self.bytes.extend_from_slice(piece);
            self.unchecked += piece.len();
            if self.bytes.len() > 2 * KEPT {
                self.bytes.drain(..self.bytes.len() - KEPT);
            }
            if self.unchecked >= CHECK_EVERY {
                self.unchecked = 0;
                if repeats(&self.bytes) {
                    return Err(ModelError::Stuck);
                }
            }
        }
        Ok(())
    }
}

fn repeats(bytes: &[u8]) -> bool {
    (1..=MAX_PERIOD).any(|period| {
        let length = MIN_REPEATED.max(10 * period);
        bytes.len() >= length && {
            let tail = &bytes[bytes.len() - length..];
            tail[period..] == tail[..length - period]
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(text: &str) -> Result<(), ModelError> {
        let mut tail = Tail::default();
        text.as_bytes().chunks(7).try_for_each(|piece| tail.push(&String::from_utf8_lossy(piece)))
    }

    #[test]
    fn a_repeating_tail_is_stuck() {
        for unit in ["a", "\n", "the same words again. ", &"x1 y2 z3 ".repeat(40)] {
            let text = format!("Some normal start. {}", unit.repeat(12_000 / unit.len()));
            assert!(matches!(feed(&text), Err(ModelError::Stuck)), "{unit:?}");
        }
    }

    #[test]
    fn rulers_and_numbered_lines_are_not_stuck() {
        assert!(feed(&"=".repeat(200)).is_ok());
        let lines: String = (0..2000).map(|number| format!("| row {number} | ok |\n")).collect();
        assert!(feed(&lines).is_ok());
    }
}
