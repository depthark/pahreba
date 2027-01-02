//! Other agents (Pi, Claude Code, Codex, `OpenCode`, Gemini CLI) through the Agent Client Protocol.
//!
//! Version 1, the stable one: <https://agentclientprotocol.com/protocol/v1/overview>. Newline
//! delimited JSON-RPC over standard input and output. The client here is our own and small: the
//! official Rust crate brings an async runtime interface and a large generated schema, while we
//! need five methods and read every message as untrusted JSON anyway.
//!
//! Stayput's promise does **not** cover a guest agent: it has its own loop. It runs in our sandbox
//! (see `SANDBOX.md`): the caller lets the Guard ask the person, starts the agent with
//! `Sandbox::spawn` and hands the result to [`Guest::sandboxed`]. [`Guest::new`] runs an agent
//! without a sandbox, only on the person's word, and refuses `sandbox: true`.
//!
//! What the client never does: announce file system or terminal abilities, answer a permission
//! question with "always", or read what the agent writes to standard error.
//!
//! Nothing is inherited. Without a sandbox the program that starts a guest passes the whole
//! environment in [`GuestOptions::env`], and `PATH` there is used to find the program.

mod agents;
mod ask;
mod clean;
mod guest;
mod process;
mod updates;

pub use agents::{AgentEntry, find_program, known_agent, known_agents};
pub use clean::{line as clean_line, text as clean_text};
pub use guest::{Guest, GuestError, GuestOptions, Timings};
pub use process::{Process, Read1};
