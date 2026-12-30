//! Other agents (Pi, Claude Code, Codex, `OpenCode`, Gemini CLI) through the Agent Client Protocol.
//!
//! Version 1, the stable one: <https://agentclientprotocol.com/protocol/v1/overview>. Newline
//! delimited JSON-RPC over standard input and output. The client here is our own and small: the
//! official Rust crate brings an async runtime interface and a large generated schema, while we
//! need five methods and read every message as untrusted JSON anyway.
//!
//! Vatra's promise does **not** cover a guest agent: it has its own loop. It is meant to run in
//! our sandbox. Until `vatra-sandbox` can hold a long running process (see `SANDBOX.md`),
//! [`Guest::new`] refuses `sandbox: true` and never runs such a request without a sandbox.
//!
//! What the client never does: announce file system or terminal abilities, answer a permission
//! question with "always", or read what the agent writes to standard error.
//!
//! The program that starts a guest passes the whole environment of the agent in
//! [`GuestOptions::env`]; nothing is inherited. `PATH` there is used to find the program.

mod agents;
mod ask;
mod clean;
mod guest;
mod process;
mod updates;

pub use agents::{AgentEntry, find_program, known_agent, known_agents};
pub use guest::{Guest, GuestError, GuestOptions, Timings};
