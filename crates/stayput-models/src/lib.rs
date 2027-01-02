//! Adapters for model engines (decisions 0009 and 0022).
#![forbid(unsafe_code)]

mod anthropic;
mod cloud;
pub mod exam;
mod interactions;
mod marks;
pub mod metering;
mod openai_chat;
mod opencode;
mod responses;
mod sse;
mod stream;
#[cfg(test)]
mod tests;
mod vault;

pub use cloud::{Offer, Provider, connect, offers};
pub use openai_chat::{OpenAiChat, find_local};
pub use vault::{Secret, ServerKey, Vault, VaultError};
