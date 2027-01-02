//! CONTRACT: the public functions are changed only by the lead architect. Built in wave 2.
//!
//! 24 short tests that decide a model's grade (decision 0009). Tool results are written in the
//! tests, so nothing real happens, and fixed code does the scoring. Temperature cannot be set
//! through the model interface, so two runs of one model can differ.

mod questions;

use std::{path::Path, path::PathBuf, time::Duration};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use stayput_contracts::{Block, Grade, Locality, Message, Model, ModelError, ModelInfo, ModelRequest, Role, ToolSpec};
use tokio::time::{Instant, timeout_at};

use questions::{Kind, QUESTIONS, Question, Want};

/// Raise this when a question, a tool or the scoring changes.
const VERSION: u32 = 1;
const SINGLE: u32 = 12;
const MULTI: u32 = 12;
const RECOVERY: u32 = 4;
const TIME_LIMIT: Duration = Duration::from_secs(900);
/// Room for models that think before they answer.
const MAX_OUTPUT: u32 = 4096;
const MAX_FILE: u64 = 64 * 1024;
const SYSTEM: &str = "You are a careful assistant working in one folder. Use the tools when the \
    answer depends on files or commands, and only then. When you know the answer, say it in one \
    short sentence.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report {
    pub grade: Grade,
    pub passed: u32,
    pub total: u32,
}

/// What an exam belongs to. Any difference means the exam is of another model.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Key {
    provider: String,
    model: String,
    context_tokens: Option<u64>,
    locality: Locality,
    /// The engine's size of a fixed request. It changes with the chat template and the tokenizer,
    /// which the model interface does not otherwise show.
    probe_tokens: Option<u64>,
    exam_version: u32,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Score {
    single: u32,
    multi: u32,
    /// Also counted in `multi`.
    recovery: u32,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    key: Key,
    score: Score,
}

impl Score {
    fn count(&mut self, kind: Kind) {
        match kind {
            Kind::Single => self.single += 1,
            Kind::Multi => self.multi += 1,
            Kind::Recovery => {
                self.multi += 1;
                self.recovery += 1;
            }
        }
    }

    fn is_possible(&self) -> bool {
        self.single <= SINGLE && self.multi <= MULTI && self.recovery <= RECOVERY.min(self.multi)
    }

    fn report(&self) -> Report {
        let grade = match (self.single, self.multi, self.recovery) {
            (11.., 10.., 3..) => Grade::A,
            (11.., ..) => Grade::B,
            _ => Grade::C,
        };
        Report { grade, passed: self.single + self.multi, total: SINGLE + MULTI }
    }
}

/// Runs the exam with scripted tool results; nothing real happens. `on_progress` gets the number of
/// finished tests. The report is saved in `folder`.
pub async fn run(model: &dyn Model, folder: &Path, on_progress: &mut dyn FnMut(u32)) -> Result<Report, ModelError> {
    let info = model.info().await?;
    let tools = questions::tools();
    let key = key_of(model, info, &tools).await?;
    let deadline = Instant::now() + TIME_LIMIT;
    let mut score = Score::default();
    let mut done = 0;
    for question in QUESTIONS {
        // A test not finished in time counts as failed.
        match timeout_at(deadline, ask(model, &tools, question)).await {
            Ok(Ok(true)) => score.count(question.kind),
            Ok(Ok(false)) | Err(_) => {}
            // What the model wrote was bad. Everything else means there was no exam.
            Ok(Err(
                ModelError::Stuck | ModelError::Protocol(_) | ModelError::Interrupted | ModelError::ContextTooLong,
            )) => {}
            Ok(Err(error)) => return Err(error),
        }
        done += 1;
        on_progress(done);
    }
    let report = score.report();
    save(folder, &Saved { key, score })
        .map_err(|error| ModelError::Protocol(format!("the exam could not be saved: {}", error.kind())))?;
    Ok(report)
}

/// The saved report, when it belongs to exactly this model, engine and version of the exam.
pub async fn saved(model: &dyn Model, folder: &Path) -> Option<Report> {
    let info = model.info().await.ok()?;
    let key = key_of(model, info, &questions::tools()).await.ok()?;
    let path = path_of(folder, &key);
    let size = std::fs::metadata(&path).ok().filter(std::fs::Metadata::is_file)?.len();
    if size > MAX_FILE {
        return None;
    }
    let saved: Saved = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    (saved.key == key && saved.score.is_possible()).then(|| saved.score.report())
}

async fn key_of(model: &dyn Model, info: ModelInfo, tools: &[ToolSpec]) -> Result<Key, ModelError> {
    let messages = [user_text("Say yes.")];
    let probe = ModelRequest { system: SYSTEM, tools, messages: &messages, max_output: MAX_OUTPUT };
    Ok(Key {
        probe_tokens: model.count_tokens(probe).await?,
        provider: info.provider,
        model: info.id,
        context_tokens: info.context_tokens,
        locality: info.locality,
        exam_version: VERSION,
    })
}

/// Named by a hash: model names are foreign text and must not choose paths.
fn path_of(folder: &Path, key: &Key) -> PathBuf {
    let digest = Sha256::digest(format!("{key:?}").as_bytes());
    let name: String = digest.iter().take(12).map(|byte| format!("{byte:02x}")).collect();
    folder.join(format!("exam-{name}.json"))
}

fn save(folder: &Path, saved: &Saved) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let path = path_of(folder, &saved.key);
    // Written aside and renamed, so a crash leaves the old exam or none.
    let draft = path.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&draft, serde_json::to_vec_pretty(saved)?)?;
    std::fs::rename(draft, path)
}

fn user_text(text: &str) -> Message {
    Message { role: Role::User, blocks: vec![Block::Text { text: text.to_owned() }] }
}

/// Plays one test. It passes when the model made exactly the expected calls, in order, and then
/// gave the expected answer.
async fn ask(model: &dyn Model, tools: &[ToolSpec], question: &Question) -> Result<bool, ModelError> {
    let mut messages = vec![user_text(question.prompt)];
    let mut done = 0;
    // One turn for each step and one for the answer.
    for _ in 0..=question.steps.len() {
        let request = ModelRequest { system: SYSTEM, tools, messages: &messages, max_output: MAX_OUTPUT };
        let completion = model.complete(request, &mut |_| {}).await?;
        let mut results = Vec::new();
        let mut answer = String::new();
        for block in &completion.blocks {
            match block {
                Block::Text { text } => answer.push_str(text),
                Block::ToolCall { id, name, args_json } => {
                    let Some(step) = question.steps.get(done) else { return Ok(false) };
                    if name != step.tool || !args_match(args_json, step.args) {
                        return Ok(false);
                    }
                    done += 1;
                    results.push(Block::ToolResult {
                        call_id: id.clone(),
                        content: step.result.to_owned(),
                        is_error: step.fails,
                    });
                }
                Block::ToolResult { .. } | Block::Opaque { .. } => {}
            }
        }
        if results.is_empty() {
            let answer = answer.to_lowercase();
            return Ok(done == question.steps.len() && answer.contains(&question.answer.to_lowercase()));
        }
        messages.push(Message { role: Role::Assistant, blocks: completion.blocks });
        messages.push(Message { role: Role::User, blocks: results });
    }
    Ok(false)
}

/// Exactly the expected names, all of them strings. Nothing is repaired.
fn args_match(args_json: &str, wanted: &[(&str, Want)]) -> bool {
    let Ok(Value::Object(args)) = serde_json::from_str(args_json) else { return false };
    args.len() == wanted.len()
        && wanted.iter().all(|(name, want)| {
            let Some(value) = args.get(*name).and_then(Value::as_str) else { return false };
            match want {
                Want::Is(expected) => value.trim().trim_start_matches("./").trim_end_matches('/') == *expected,
                Want::Has(part) => value.to_lowercase().contains(&part.to_lowercase()),
            }
        })
}

/// The JSON schema of a tool whose arguments are all required strings.
fn schema(names: &[&str]) -> Value {
    let properties: serde_json::Map<String, Value> =
        names.iter().map(|name| ((*name).to_owned(), json!({ "type": "string" }))).collect();
    json!({ "type": "object", "properties": properties, "required": names, "additionalProperties": false })
}

#[cfg(test)]
#[path = "tests/exam.rs"]
mod tests;
