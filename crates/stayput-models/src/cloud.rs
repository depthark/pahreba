//! CONTRACT: the public functions are changed only by the lead architect.
//!
//! The providers in the cloud (decision 0022). Everything they have in common: one host for each key, no
//! redirects, no proxy, fixed texts for errors.

use std::{fmt, str::FromStr, time::Duration};

use reqwest::{
    Method, RequestBuilder,
    header::{HeaderMap, HeaderName, HeaderValue},
};
use serde::Serialize;
use serde_json::{Value, value::RawValue};
use stayput_contracts::{Locality, Model, ModelError, ModelInfo};

use crate::{
    anthropic::Anthropic,
    interactions::Interactions,
    opencode,
    responses::Responses,
    stream::{self, Limits, Open, protocol, unreachable},
    vault::{Vault, VaultError},
};

/// Who answers. `OpenCodeGo` is the subscription and `OpenCode` the prepaid credit of the same account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    Anthropic,
    OpenAi,
    Google,
    OpenCodeGo,
    OpenCode,
}

impl Provider {
    pub const ALL: [Self; 5] = [Self::Anthropic, Self::OpenAi, Self::Google, Self::OpenCodeGo, Self::OpenCode];

    /// The name on the command line and in the journal.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Anthropic => "anthropic",
            Self::OpenAi => "openai",
            Self::Google => "google",
            Self::OpenCodeGo => "opencode-go",
            Self::OpenCode => "opencode",
        }
    }

    /// The name of its key. OpenCode has one key for the subscription and the credit.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::OpenCodeGo => "opencode",
            other => other.name(),
        }
    }

    #[must_use]
    pub const fn default_model(self) -> &'static str {
        match self {
            Self::Anthropic => "claude-sonnet-5-6",
            Self::OpenAi => "gpt-6.2-sol",
            Self::Google => "gemini-helium",
            // Open weights, and by OpenCode's list neither kept nor used for training.
            Self::OpenCodeGo | Self::OpenCode => "glm-5.3",
        }
    }

    /// The only host its key is ever sent to.
    pub(crate) const fn host(self) -> &'static str {
        match self {
            Self::Anthropic => "api.anthropic.com",
            Self::OpenAi => "api.openai.com",
            Self::Google => "generativelanguage.googleapis.com",
            Self::OpenCodeGo | Self::OpenCode => "opencode.ai",
        }
    }

    fn headers(self, key: &str) -> Result<HeaderMap, ModelError> {
        let (name, value) = match self {
            Self::Anthropic => (HeaderName::from_static("x-api-key"), key.to_owned()),
            Self::Google => (HeaderName::from_static("x-goog-api-key"), key.to_owned()),
            _ => (reqwest::header::AUTHORIZATION, format!("Bearer {key}")),
        };
        let mut value = HeaderValue::from_str(&value).map_err(|_| ModelError::Unauthorized)?;
        value.set_sensitive(true);
        Ok(HeaderMap::from_iter([(name, value)]))
    }
}

impl fmt::Display for Provider {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(self.name())
    }
}

impl FromStr for Provider {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        Self::ALL.into_iter().find(|provider| provider.name() == text).ok_or(())
    }
}

/// A model a provider offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub id: String,
    pub context_tokens: Option<u64>,
    /// The provider says that it trains on what this model is sent.
    pub trains: bool,
}

/// The model `id` of a provider, or its default one.
///
/// # Errors
/// [`ModelError::Unauthorized`] when no key is saved.
pub async fn connect(vault: &Vault, provider: Provider, id: Option<&str>) -> Result<Box<dyn Model>, ModelError> {
    open(Endpoint::new(vault, provider)?, provider, id).await
}

pub(crate) async fn open(
    endpoint: Endpoint,
    provider: Provider,
    id: Option<&str>,
) -> Result<Box<dyn Model>, ModelError> {
    let id = id.unwrap_or(provider.default_model());
    // The name becomes part of an address.
    if !is_name(id) {
        return Err(protocol("this is not a model name"));
    }
    Ok(match provider {
        Provider::Anthropic => Box::new(Anthropic::new(endpoint, id)),
        Provider::OpenAi => Box::new(Responses::new(endpoint, id)),
        Provider::Google => Box::new(Interactions::new(endpoint, id)),
        Provider::OpenCodeGo | Provider::OpenCode => opencode::open(&endpoint, provider, id).await?,
    })
}

/// The models of a provider that can work with text and tools, as far as it tells.
///
/// # Errors
/// [`ModelError::Unauthorized`] when no key is saved.
pub async fn offers(vault: &Vault, provider: Provider) -> Result<Vec<Offer>, ModelError> {
    offers_of(&Endpoint::new(vault, provider)?, provider).await
}

pub(crate) async fn offers_of(endpoint: &Endpoint, provider: Provider) -> Result<Vec<Offer>, ModelError> {
    let (path, list, id, context) = match provider {
        Provider::Anthropic => ("/v1/models?limit=1000", "data", "id", "max_input_tokens"),
        Provider::OpenAi => ("/v1/models", "data", "id", ""),
        Provider::Google => ("/v1beta/models?pageSize=1000", "models", "name", "inputTokenLimit"),
        Provider::OpenCodeGo | Provider::OpenCode => return opencode::offers(endpoint, provider).await,
    };
    let reply = endpoint.read_json(endpoint.request(Method::GET, path)).await?;
    let offers = reply[list].as_array().into_iter().flatten().filter_map(|model| {
        let id = model[id].as_str()?;
        let id = id.strip_prefix("models/").unwrap_or(id);
        let offer = Offer { id: id.to_owned(), context_tokens: model[context].as_u64(), trains: false };
        (is_name(id) && writes_text(provider, id)).then_some(offer)
    });
    Ok(offers.collect())
}

/// OpenAI and Google list models for pictures, speech and search next to the others, without a mark.
fn writes_text(provider: Provider, id: &str) -> bool {
    const OTHER: [&str; 16] = [
        "image",
        "audio",
        "realtime",
        "transcribe",
        "tts",
        "live",
        "search",
        "embedding",
        "moderation",
        "instruct",
        "translate",
        "omni",
        "banana",
        "robotics",
        "chat",
        "computer-use",
    ];
    match provider {
        Provider::OpenAi => id.starts_with("gpt-") && !OTHER.iter().any(|word| id.contains(word)),
        Provider::Google => id.starts_with("gemini-") && !OTHER.iter().any(|word| id.contains(word)),
        _ => true,
    }
}

pub(crate) fn is_name(id: &str) -> bool {
    let plain = id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_'));
    plain && (1..=128).contains(&id.len()) && !id.starts_with('.')
}

/// The output limit of a request counts the thinking too, and these models think before they act.
const THINKING: u32 = 16 * 1024;

pub(crate) const fn room(max_output: u32) -> u32 {
    max_output.saturating_add(THINKING)
}

/// Where the requests of one provider go, with its key.
#[derive(Clone, Debug)]
pub(crate) struct Endpoint {
    client: reqwest::Client,
    base: String,
    /// The key is marked sensitive, so it prints as `Sensitive`.
    headers: HeaderMap,
    /// The name of the provider in the journal and on its opaque blocks.
    pub provider: &'static str,
    pub limits: Limits,
}

impl Endpoint {
    fn new(vault: &Vault, provider: Provider) -> Result<Self, ModelError> {
        Self::at(vault, provider, format!("https://{}", provider.host()), true)
    }

    /// For the fake server of this crate's tests. It does not exist in any other build.
    #[cfg(test)]
    pub fn for_test(vault: &Vault, provider: Provider, port: u16) -> Result<Self, ModelError> {
        Self::at(vault, provider, format!("http://127.0.0.1:{port}"), false)
    }

    fn at(vault: &Vault, provider: Provider, base: String, https_only: bool) -> Result<Self, ModelError> {
        let key = vault.key_for(provider.key(), provider.host()).map_err(|error| match error {
            VaultError::NoKey(_) => ModelError::Unauthorized,
            other => ModelError::Unreachable(other.to_string()),
        })?;
        // No redirects and no proxy from the environment: the key goes to one host directly.
        let client = reqwest::Client::builder()
            .user_agent(concat!("stayput/", env!("CARGO_PKG_VERSION")))
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .https_only(https_only)
            .connect_timeout(Duration::from_secs(20))
            .build()
            .map_err(unreachable)?;
        let headers = provider.headers(key.expose())?;
        Ok(Self { client, base, headers, provider: provider.name(), limits: Limits::cloud() })
    }

    /// The same host and key, below a path.
    pub fn below(&self, path: &str) -> Self {
        Self { base: format!("{}{path}", self.base), ..self.clone() }
    }

    pub fn with_header(mut self, name: &'static str, value: HeaderValue) -> Self {
        self.headers.insert(name, value);
        self
    }

    pub fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.client.request(method, format!("{}{path}", self.base)).headers(self.headers.clone())
    }

    pub fn post(&self, path: &str, body: &impl Serialize) -> Result<RequestBuilder, ModelError> {
        let body = serde_json::to_string(body).map_err(|_| protocol("the request could not be written"))?;
        Ok(self.request(Method::POST, path).header("content-type", "application/json").body(body))
    }

    /// Sends a request whose answer is streamed.
    pub async fn open(&self, request: RequestBuilder) -> Result<Open, ModelError> {
        let mut open = stream::send(request, self.limits).await?;
        check(&mut open).await?;
        Ok(open)
    }

    /// A short request with a small JSON reply.
    pub async fn read_json(&self, request: RequestBuilder) -> Result<Value, ModelError> {
        let mut open = self.open(request.timeout(Duration::from_secs(30))).await?;
        let text = stream::long_text(&mut open).await?;
        serde_json::from_str(&text).map_err(|_| protocol("the reply is not valid"))
    }

    pub fn info(&self, id: &str, context_tokens: Option<u64>) -> ModelInfo {
        let provider = self.provider.to_owned();
        ModelInfo { provider, id: id.to_owned(), context_tokens, locality: Locality::Cloud }
    }
}

/// Only these names of errors are repeated to the user; the rest of a reply is foreign text.
const ERROR_TYPES: [&str; 11] = [
    "invalid_request_error",
    "not_found_error",
    "billing_error",
    "permission_error",
    "api_error",
    "overloaded_error",
    "model_not_found",
    "INVALID_ARGUMENT",
    "FAILED_PRECONDITION",
    "NOT_FOUND",
    "MissingSessionID",
];

/// Nothing gets better by trying again; somebody has to pay or raise a limit.
fn is_money(error: &Value) -> bool {
    let code = error["code"].as_str().unwrap_or_default();
    error["type"] == "insufficient_quota"
        || code == "insufficient_quota"
        || code == "credit_balance_exhausted"
        || code.ends_with("_spend_limit_exceeded")
        || code.ends_with("_usage_limit_exceeded")
}

pub(crate) fn is_too_long(error: &Value) -> bool {
    error["code"] == "context_length_exceeded"
        || error["message"].as_str().is_some_and(|message| {
            message.contains("prompt is too long") || message.contains("exceeds the maximum number of tokens")
        })
}

/// An error in the middle of a stream.
pub(crate) fn mid_stream(error: &Value) -> ModelError {
    if is_too_long(error) {
        return ModelError::ContextTooLong;
    }
    if is_money(error) {
        return no_money();
    }
    let kind = |name: &str| error[name].as_str().unwrap_or_default();
    match (kind("type"), kind("code")) {
        ("overloaded_error" | "rate_limit_error", _)
        | (_, "rate_limit_exceeded" | "slow_down" | "server_is_overloaded") => ModelError::Busy { retry_after_s: None },
        ("authentication_error" | "permission_error", _) | (_, "invalid_api_key") => ModelError::Unauthorized,
        ("request_too_large", _) => ModelError::ContextTooLong,
        _ => ModelError::Interrupted,
    }
}

fn no_money() -> ModelError {
    ModelError::Unreachable("the provider says that the credit or a limit of this account is used up".to_owned())
}

async fn check(open: &mut Open) -> Result<(), ModelError> {
    let status = open.response.status().as_u16();
    if status == 200 {
        return Ok(());
    }
    let retry_after_s = stream::retry_after(&open.response);
    let simple = match status {
        401 | 403 => Some(ModelError::Unauthorized),
        529 => Some(ModelError::Busy { retry_after_s }),
        413 => Some(ModelError::ContextTooLong),
        300..=399 => Some(protocol("the server tried to redirect, which is not followed")),
        500.. => Some(ModelError::Unreachable(format!("the provider has a problem, status {status}"))),
        _ => None,
    };
    if let Some(error) = simple {
        return Err(error);
    }
    let body: Value = serde_json::from_str(&stream::body_text(open).await).unwrap_or_default();
    // Google puts the error of a streamed request into a list.
    let error = if body.is_array() { &body[0]["error"] } else { &body["error"] };
    let bad_key = error["details"].as_array().into_iter().flatten().any(|detail| detail["reason"] == "API_KEY_INVALID");
    Err(if is_money(error) {
        no_money()
    } else if status == 429 {
        ModelError::Busy { retry_after_s }
    } else if bad_key {
        ModelError::Unauthorized
    } else if is_too_long(error) {
        ModelError::ContextTooLong
    } else {
        let names = [&error["code"], &error["type"], &error["status"]];
        let kind = ERROR_TYPES.iter().find(|kind| names.iter().any(|name| *name == **kind)).unwrap_or(&"");
        // Not `Protocol`: a refused request says nothing about the model, and the exam must not count
        // it against it.
        let text = format!("the provider refused the request, status {status} {kind}");
        ModelError::Unreachable(text.trim_end().to_owned())
    })
}

/// A block exactly as the provider sent it.
pub(crate) fn raw(raw_json: &str) -> Result<Box<RawValue>, ModelError> {
    RawValue::from_string(raw_json.to_owned()).map_err(|_| protocol("a saved block of the conversation is damaged"))
}
