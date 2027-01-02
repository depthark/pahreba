//! Adapters for model engines (decision 0009).
#![forbid(unsafe_code)]

mod anthropic;
pub mod exam;
pub mod metering;
mod openai_chat;
mod sse;
mod stream;
#[cfg(test)]
mod tests;
mod vault;

pub use anthropic::Anthropic;
pub use openai_chat::{OpenAiChat, find_local};
pub use vault::{Secret, ServerKey, Vault, VaultError};
