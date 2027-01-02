//! Models through an account at OpenCode, checked against opencode.ai/docs on 2027-01-02.
//!
//! Its list says how each model is spoken to. Only the kind is taken from the list, never an address.

use std::time::{SystemTime, UNIX_EPOCH};

use reqwest::{Method, header::HeaderValue};
use serde_json::Value;
use stayput_contracts::{Completion, Model, ModelError, ModelFuture, ModelInfo, ModelRequest, StreamEvent};

use crate::{
    anthropic::Anthropic,
    cloud::{Endpoint, Offer, Provider, is_name},
    interactions::Interactions,
    openai_chat::OpenAiChat,
    responses::Responses,
    stream::protocol,
};

const fn base(provider: Provider) -> &'static str {
    match provider {
        Provider::OpenCodeGo => "/inference/go",
        _ => "/inference",
    }
}

async fn list(endpoint: &Endpoint, provider: Provider) -> Result<Vec<Value>, ModelError> {
    let request = endpoint.below(base(provider)).request(Method::GET, "/v1/models");
    match endpoint.read_json(request).await?["data"].take() {
        Value::Array(models) => Ok(models),
        _ => Err(protocol("the list of models is not valid")),
    }
}

/// Models that only look at pictures or make vectors cannot work.
fn works(model: &Value) -> bool {
    model["type"] == "chat" && model["capabilities"]["tools"]["supported"] == true
}

fn context(model: &Value) -> Option<u64> {
    model["limit"]["input"].as_u64().or_else(|| model["limit"]["context"].as_u64())
}

pub(crate) async fn offers(endpoint: &Endpoint, provider: Provider) -> Result<Vec<Offer>, ModelError> {
    let models = list(endpoint, provider).await?;
    let offers = models.iter().filter(|model| works(model)).filter_map(|model| {
        let id = model["id"].as_str().filter(|id| is_name(id))?.to_owned();
        Some(Offer { id, context_tokens: context(model), trains: model["go"]["training"] == true })
    });
    Ok(offers.collect())
}

pub(crate) async fn open(endpoint: &Endpoint, provider: Provider, id: &str) -> Result<Box<dyn Model>, ModelError> {
    let models = list(endpoint, provider).await?;
    let found = models.iter().find(|model| model["id"] == id && works(model));
    let model = found.ok_or_else(|| ModelError::Unreachable("the provider has no such model".to_owned()))?;
    // One number for the whole conversation, which OpenCode asks for. It says nothing about the person.
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_nanos());
    let session = HeaderValue::from_str(&format!("stayput-{now:x}-{}", std::process::id()))
        .map_err(|_| protocol("the request could not be written"))?;
    let endpoint = endpoint.below(base(provider)).with_header("x-opencode-session", session);
    let info = endpoint.info(id, context(model));
    let inner: Box<dyn Model> = match model["recommended_api"].as_str() {
        Some("messages") => Box::new(Anthropic::new(endpoint.below("/anthropic"), id)),
        Some("responses") => Box::new(Responses::new(endpoint.below("/openai"), id)),
        Some("interactions") => Box::new(Interactions::new(endpoint.below("/google"), id)),
        // `chat-completions`. OpenCode also translates it for every model with a kind we do not know.
        _ => Box::new(OpenAiChat::cloud(endpoint.below("/openai"), id)),
    };
    Ok(Box::new(Listed { inner, info }))
}

/// A model whose size is known from the list.
struct Listed {
    inner: Box<dyn Model>,
    info: ModelInfo,
}

impl Model for Listed {
    fn info(&self) -> ModelFuture<'_, ModelInfo> {
        Box::pin(async { Ok(self.info.clone()) })
    }

    /// Counting is not part of what OpenCode passes on.
    fn count_tokens<'a>(&'a self, _: ModelRequest<'a>) -> ModelFuture<'a, Option<u64>> {
        Box::pin(async { Ok(None) })
    }

    fn complete<'a>(
        &'a self,
        request: ModelRequest<'a>,
        on_event: &'a mut dyn FnMut(StreamEvent),
    ) -> ModelFuture<'a, Completion> {
        self.inner.complete(request, on_event)
    }
}
