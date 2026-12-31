//! Tools of MCP servers that the person added (decision 0018).
//!
//! The Model Context Protocol over standard input and output. We speak the handshake of
//! 2025-11-25 and older (`initialize`); a server that only knows 2026-07-28 turns that down and is
//! asked with `server/discover` instead. <https://modelcontextprotocol.io/specification>
//!
//! The server runs in the sandbox of guests, in an empty folder of its own, after the person said
//! yes. It gets nothing from us but the calls, and each call is a `Send` that the person approves.
//! Everything it says is foreign text: cleaned, limited, and never a reason to wait for ever.

mod client;
mod start;
mod toolbox;

pub use client::{Problem, Timings};
pub use start::{Launch, Server, StartError, start};
pub use toolbox::{LeftOut, Toolbox, Why};
