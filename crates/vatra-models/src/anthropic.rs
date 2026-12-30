//! CONTRACT: the public functions are changed only by the lead architect. Built in wave 2.

use vatra_contracts::{Completion, Model, ModelError, ModelFuture, ModelInfo, ModelRequest, StreamEvent};

use crate::vault::Vault;

/// The Anthropic Messages API.
#[derive(Debug)]
pub struct Anthropic {
    _private: (),
}

impl Anthropic {
    pub const DEFAULT_MODEL: &str = "claude-sonnet-5-6";

    /// # Errors
    /// [`ModelError::Unauthorized`] when no key is saved.
    pub fn new(_vault: &Vault, _model: &str) -> Result<Self, ModelError> {
        Err(ModelError::Unauthorized)
    }
}

impl Model for Anthropic {
    fn info(&self) -> ModelFuture<'_, ModelInfo> {
        Box::pin(async { Err(ModelError::Unauthorized) })
    }

    fn count_tokens<'a>(&'a self, _request: ModelRequest<'a>) -> ModelFuture<'a, Option<u64>> {
        Box::pin(async { Ok(None) })
    }

    fn complete<'a>(
        &'a self,
        _request: ModelRequest<'a>,
        _on_event: &'a mut dyn FnMut(StreamEvent),
    ) -> ModelFuture<'a, Completion> {
        Box::pin(async { Err(ModelError::Unauthorized) })
    }
}
