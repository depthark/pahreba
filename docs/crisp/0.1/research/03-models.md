# 03 Models: adapters, exam, metering (2026-12-30)

## 1. Recommendation

Ship two adapters: `openai_chat` (llama-server) and `anthropic` (the one cloud provider, default `claude-sonnet-5-6`, configurable); claim no support for other engines yet. Treat every tool call as untrusted text and validate it in Pahreba, because local enforcement failed in our probes. Use `reqwest` 0.13 (rustls) on current_thread tokio. On macOS say energy is not measured; a user-entered wattage gives a labelled estimate. An ungraded model is grade C, and a grade only removes power, never adds it past the Guard.

## 2. Evidence

llama-server b12774, model Qwen3.5-0.8B Q4_K_M, own server on a spare port (stopped):
- **Default port is 9931**, not 8080 (`--help`). Probe both.
- `--jinja` is default. Streamed tool calls: first delta `index,id,name`, then `index` + `arguments` fragments, `finish_reason:"tool_calls"`, then `choices:[]` with `usage` and `timings` (needs `stream_options.include_usage`).
- **Schema not enforced:** enum `red|green` produced `"purple"`, also with `strict:true`. **`tool_choice` "required" and named not enforced:** repeating text until `max_tokens`. Own grammar plus tools: HTTP 400 `Cannot use custom grammar constraints with tools.`
- Model and context: `GET /v1/models` (`data[0].id`, `meta.{n_ctx,n_params,size,ftype}`), `GET /props` (`default_generation_settings.n_ctx` per slot, `build_info`, `chat_template`).
- Exact counts: `POST /v1/chat/completions/input_tokens` gave 271, equal to `usage.prompt_tokens`; per response `timings.{cache_n,prompt_n,prompt_ms,predicted_n,predicted_ms}`. `/metrics` (needs `--metrics`) and `/slots` are not needed.
- `/health` 503 loading, 200 ready. Overflow: 400 `exceed_context_size_error`. Disconnect freed the slot in 0.06 s.
- Thinking is on by default: "2+2?" spent all 60 tokens in `reasoning_content`.
- `/v1/messages` also exists (probed). Router mode: `GET /models` has `status.value`, `?model=X&autoload=false` (docs only, **unverified**: https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md).
- CORS defaults to `*`; `--tools`/`--agent` add built-in shell tools. When Pahreba launches it: loopback, random `--api-key`, `--no-ui`, never `--tools`.

Cloud:
- OpenAI: "Starting with GPT-5.4, Chat Completions does not support tool calling with `reasoning_effort` values other than `none`" (https://developers.openai.com/api/docs/guides/migrate-to-responses). Current OpenAI would need a third adapter.
- Anthropic: named SSE events, `input_json_delta`, cumulative usage, mid-stream `error`, unknown events tolerated (https://platform.claude.com/docs/en/build-with-claude/streaming). $2/$10 per MTok (https://platform.claude.com/docs/en/models/overview).
- **Thinking blocks go back unchanged; on Sonnet 5.6 any change to system, tools or earlier messages is a 400** (https://platform.claude.com/docs/en/build-with-claude/preserved-thinking/prefix-checks).
- Run calls only on `stop_reason: tool_use` (https://platform.claude.com/docs/en/agents-and-tools/tool-use/strict-tool-use). No live cloud call was made (**unverified**).

HTTP spike (release, LTO, stripped; 50 runs, local fake, includes process spawn):

| | binary | no request | stream, 200 chunks | max RSS |
|---|---|---|---|---|
| ureq 3.6.1 | 1.82 MB | 10.8 ms | 13.5 ms | 3.0 MB |
| reqwest 0.13.6 + tokio | 2.37 MB | 12.0 ms | 15.1 ms | 7.3 MB |

Both meet the targets; reqwest cancels by dropping the future. TLS handshake cost **unverified**.

Metering (WattLlama):
- Watts `(gpu+cpu+dram+35)/0.88` (`server.mjs:422`), added while processing (`:435-450`); `per1k = wh/(generated/1000)`, `aboveIdle = wh - idleW*s/3600` (`energy.mjs:4,7`).
- Its stuck detector only alerts after 60 min of nonstop generation (`alerts.mjs`, `busy:`); it stops nothing.
- macOS without root: `powermetrics` refuses. Private `libIOReport` did give **GPU energy** (M3 Pro, 108 J in 9 s); CPU and DRAM read 0. `ioreg` `SystemPowerIn` updates every 60 s. Nothing is good enough per request.

Test model: `Qwen3.5-0.8B-Q4_K_M.gguf`, 532,517,120 bytes, Apache-2.0, sha256 `bd258782e35f7f458f8aced1adc053e6e92e89bc735ba3be89d38a06121dc517`, https://huggingface.co/unsloth/Qwen3.5-0.8B-GGUF/resolve/6ab461498e2023f6e3c1baea90a8f0fe38ab64d0/Qwen3.5-0.8B-Q4_K_M.gguf . Tool round trip worked; server RSS 884 MB at 16k context.

## 3. Proposed contract

`04-core.md` makes `models` depend on `core`, so message types live in `core`; adapters, exam and metering in `pahreba-models`.

```rust
pub enum Block {
    Text(String),
    ToolCall { id: String, name: String, args_json: String },   // raw, unvalidated
    ToolResult { call_id: String, content: String, is_error: bool },
    Opaque { provider: ProviderId, raw: Box<RawValue> },        // thinking, replayed verbatim
}
pub struct Message { role: Role /* User | Assistant */, blocks: Vec<Block> }
pub struct Request<'a> { system: &'a str, tools: &'a [ToolSpec], messages: &'a [Message], max_output: u32 }
pub enum Event {
    TextDelta(String), ThinkingDelta(String),
    ToolStart { index: u32, id: String, name: String },
    ToolArgs { index: u32, fragment: String },
    Block(Block),                                  // complete; this goes into history
    Done { stop: Stop, usage: Usage, timing: Timing },
}
pub enum Stop { EndTurn, ToolUse, MaxOutput, Refusal, Other(String) }
pub struct Usage { input: u64, cache_read: u64, cache_write: u64, output: u64 } // input excludes cached
pub struct Timing { wall_ms: u64, first_token_ms: u64, engine_prompt_ms: Option<f64>, engine_gen_ms: Option<f64> }
pub enum Figure { Reported(f64), Measured(f64), Estimated { value: f64, basis: String }, NotAvailable }
pub trait Model {
    async fn info(&self) -> Result<ModelInfo>;      // id, context, fingerprint, local|cloud
    async fn count_tokens(&self, r: &Request<'_>) -> Result<Option<u64>>;
    async fn stream(&self, r: &Request<'_>, sink: &mut dyn FnMut(Event)) -> Result<()>;
}
```

A stream without `Done` is an error with no runnable call. Validate args with typed serde structs (`deny_unknown_fields`, enums); failure returns an error `ToolResult`, never a repaired call. The key never enters these types (egress layer injects it); no redirects.

**Exam.** Ship **24 gating tests** of the spec's 40, as data: 12 single call (including "no tool needed"), 12 multi step (4 recover from a tool error). Later: 6 long context, 6 injection (can only lower), 4 language (not graded). Fixed code scores scripted tool results; temperature 0, no real effects. **A:** single ≥11/12, multi ≥10/12, recovery ≥3/4. **B:** single ≥11/12. **C:** anything else, including unfinished (cap 15 min). Thresholds need calibration. Duration: under 1 min for the 0.8B model on M3 Pro, 5 to 15 min for a 5 GB model on the reference laptop (both extrapolated, **unverified**). Cache: JSON in Pahreba's data directory, unwritable from the sandbox, keyed by provider, model id, `n_params/size/ftype`, chat template, build, context, thinking setting, suite version. Cloud runs ask first (cost). User sees `Exam: 12 of 24.` then `Grade B: one tool at a time, only actions that can be undone.`

**Metering.** Port only per-request records (from `timings`/`usage`, no log or slot polling), `per1k`, `aboveIdle`, and null instead of zero. Wording:
- `Tokens: 271 in, 25 out (reported by llama-server)`
- `Speed: 135 tokens per second (reported by llama-server)`; cloud: `(measured by Pahreba, includes network)`
- `Energy: not measured on this computer.`
- `Energy: about 0.5 Wh per 1,000 output tokens. Estimate from the 250 W you entered, not measured.` (`W * busy_s / 3600 / (out/1000)`)
- `Cost: about $0.01, estimate from list price.`

**Stuck generation** (stops, not just warns): `max_output`; 120 s to first byte; 60 s between deltas; turn wall limit; same call with same args 3 times; repeating text tail. Stop means dropping the connection.

**Fake server** (enough for CI; `127.0.0.1:0`, scenario files): `/health`, `/v1/models`, `/props`, `input_tokens`, `/v1/chat/completions`, `/v1/messages`; records requests. Faults: split lines and UTF-8, CRLF, 1-byte argument fragments, interleaved calls, bad JSON, schema violation, unknown tool or event, mid-stream error, early cut, missing usage, stall, endless repeat, 503, 400 overflow, 429/529 with `retry-after`, redirect, 1 MB line.

## 4. Acceptance tests

1. `cargo test -p pahreba-models sse_`: each fault gives expected events or a typed error; no panic, no call from a cut stream.
2. One scenario through both adapters yields equal `Block` lists.
3. A thinking block is replayed with byte-equal `raw`; `system` and `tools` are identical across turns.
4. Enum violation, extra field, bad JSON: tool not executed, error result returned.
5. Stall and repeat scenarios end within the limit (test clock); fake sees the disconnect.
6. API key appears in no log, journal or error; redirect not followed.
7. Discovery finds fakes on 9931 and 8080.
8. Three scripted fakes grade exactly A, B, C; stale or missing cache is C.
9. `Estimated` and `NotAvailable` print the wording above.
10. Nightly or manual: pinned model on real llama-server completes one `read` round trip.

## 5. Risks, cuts, conflicts

- Small models will often fail validation and grade C.
- Any local process can pose as llama-server on a known port; "local" must not mean trusted for effects, and private data needs a confirmed engine.
- llama.cpp changes fast (installed 1.1.0, latest v1.2.0).
- Cut: router, other engines, OpenAI Responses, router mode, model download, images, macOS power sensors (private API, GPU only), Linux sensors, idle baseline, prefill/generation split, 16 exam tests.
- Spec: "grammar forces the call shape" is false for this setup; port differs.
- **`04-core.md`:** dropping old tool bodies at 80% context breaks Anthropic's prefix check. For Anthropic, either drop thinking blocks or start a fresh conversation with a summary. `Opaque` blocks must be journaled; core's loop must accept async; `/tokenize` misses template tokens, use `input_tokens`.
- **`06-opponent.md`** cuts exam, grades and metering. Without any exam, nothing decides what a new model may do; I advise keeping at least the 12 single-call tests and token and speed reporting, and dropping energy first.
