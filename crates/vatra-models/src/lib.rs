//! Adapters for model engines (decision 0009).
#![forbid(unsafe_code)]

mod anthropic;
pub mod exam;
mod openai_chat;
mod sse;
mod vault;

pub use anthropic::Anthropic;
pub use openai_chat::{OpenAiChat, find_local};
pub use vault::{Vault, VaultError};
