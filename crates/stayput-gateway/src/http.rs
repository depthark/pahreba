//! The HTTP side: who may talk to us at all, the files of the app, pairing and the socket upgrade.
//!
//! A web page in the person's browser can send requests to this computer. The `Host` header must be
//! one of our names, so that a foreign name pointed at us (DNS rebinding) gets nothing, and a socket
//! or a pairing request must come from our own page or the window.

use std::{net::SocketAddr, sync::Arc};

use axum::{
    Router,
    body::{Body, Bytes},
    extract::{ConnectInfo, DefaultBodyLimit, Request, State, WebSocketUpgrade},
    http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;

use crate::{socket, state::Shared};

const CSP: &str = "default-src 'none'; script-src 'self'; \
    style-src 'self' 'unsafe-inline'; img-src 'self' data:; \
    font-src 'self'; connect-src 'self'; manifest-src 'self'; worker-src 'self'; base-uri 'none'; \
    form-action 'none'; frame-ancestors 'none'";

const HEADERS: [(&str, &str); 7] = [
    ("content-security-policy", CSP),
    ("x-content-type-options", "nosniff"),
    ("referrer-policy", "no-referrer"),
    ("cross-origin-opener-policy", "same-origin"),
    ("cross-origin-resource-policy", "same-origin"),
    ("x-frame-options", "DENY"),
    ("cache-control", "no-store"),
];

pub fn router(shared: Arc<Shared>) -> Router {
    Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/pair", post(pair))
        .route("/v1", get(upgrade))
        .fallback(file)
        .layer(DefaultBodyLimit::max(1024))
        .layer(middleware::from_fn_with_state(shared.clone(), guard))
        .with_state(shared)
}

/// Exactly one value of a header, as text.
fn only(headers: &HeaderMap, name: header::HeaderName) -> Option<&str> {
    let mut all = headers.get_all(name).iter();
    match (all.next(), all.next()) {
        (Some(value), None) => value.to_str().ok(),
        _ => None,
    }
}

fn ours(shared: &Shared, headers: &HeaderMap, uri: &Uri) -> bool {
    let known = |name: &str| shared.hosts.iter().any(|host| host.eq_ignore_ascii_case(name));
    only(headers, header::HOST).is_some_and(known) && uri.authority().is_none_or(|a| known(a.as_str()))
}

fn allowed_origin(shared: &Shared, headers: &HeaderMap) -> bool {
    only(headers, header::ORIGIN).is_some_and(|origin| shared.origins.iter().any(|known| known == origin))
}

async fn guard(State(shared): State<Arc<Shared>>, request: Request, next: Next) -> Response {
    let mut response = if ours(&shared, request.headers(), request.uri()) {
        next.run(request).await
    } else {
        (shared.log)("refused: a request with a foreign Host");
        StatusCode::FORBIDDEN.into_response()
    };
    for (name, value) in HEADERS {
        response.headers_mut().insert(name, HeaderValue::from_static(value));
    }
    response
}

async fn upgrade(
    State(shared): State<Arc<Shared>>,
    ConnectInfo(from): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    if !allowed_origin(&shared, &headers) {
        (shared.log)("refused: a socket with a foreign or no Origin");
        return StatusCode::FORBIDDEN.into_response();
    }
    if !shared.may_try(from.ip()) {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }
    let Ok(place) = shared.connections.clone().try_acquire_owned() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    ws.max_message_size(stayput_host::MAX_CLIENT_LINE).max_frame_size(stayput_host::MAX_CLIENT_LINE).on_upgrade(
        move |socket| async move {
            socket::client(socket, shared, from.ip()).await;
            drop(place);
        },
    )
}

#[derive(Deserialize)]
struct Code {
    code: String,
}

/// A JSON body makes a foreign page ask first (preflight), which we do not answer.
async fn pair(
    State(shared): State<Arc<Shared>>,
    ConnectInfo(from): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if headers.contains_key(header::ORIGIN) && !allowed_origin(&shared, &headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !shared.may_try(from.ip()) {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }
    let json = only(&headers, header::CONTENT_TYPE).is_some_and(|kind| kind.starts_with("application/json"));
    let Some(Code { code }) = json.then(|| serde_json::from_slice(&body).ok()).flatten() else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Ok(paired) = shared.devices.redeem(&code) else {
        shared.failed_try(from.ip());
        return StatusCode::FORBIDDEN.into_response();
    };
    (shared.log)("a device was paired");
    let answer = serde_json::json!({ "token": paired.token, "right": paired.right });
    ([(header::CONTENT_TYPE, "application/json")], answer.to_string()).into_response()
}

fn content_type(name: &str) -> &'static str {
    match name.rsplit_once('.').map(|(_, ending)| ending) {
        Some("html") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json" | "map") => "application/json",
        Some("webmanifest") => "application/manifest+json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    }
}

/// Only plain names: nothing encoded, nothing hidden, no way up.
fn asset_name(path: &str) -> Option<&str> {
    let name = path.strip_prefix('/')?;
    let name = if name.is_empty() { "index.html" } else { name };
    let plain = |part: &str| !part.is_empty() && !part.starts_with('.');
    (!name.contains(['\\', '%', '\0', ':']) && name.split('/').all(plain)).then_some(name)
}

async fn file(State(shared): State<Arc<Shared>>, method: Method, uri: Uri) -> Response {
    if method != Method::GET && method != Method::HEAD {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let Some(name) = asset_name(uri.path()).map(str::to_owned) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let kind = content_type(&name);
    let read = tokio::task::spawn_blocking(move || shared.assets.get(&name)).await;
    match read {
        Ok(Some(bytes)) => ([(header::CONTENT_TYPE, kind)], Body::from(bytes)).into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}
