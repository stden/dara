//! Pre-configured Axum / Tower HTTP middleware layers (body limits, timeouts, compression, CORS).

use std::time::Duration;

use axum::{
    extract::DefaultBodyLimit,
    http::{Method, StatusCode},
};
use tower_http::{
    classify::{ServerErrorsAsFailures, SharedClassifier},
    compression::CompressionLayer,
    cors::{Any, CorsLayer},
    timeout::TimeoutLayer,
    trace::TraceLayer,
};

/// Limit incoming request payloads to `max_bytes`.
pub fn body_limit_layer(max_bytes: usize) -> DefaultBodyLimit {
    DefaultBodyLimit::max(max_bytes)
}

/// Gzip response compression layer.
#[must_use]
pub fn compression_layer() -> CompressionLayer {
    CompressionLayer::new()
}

/// Request timeout layer returning `408 Request Timeout` when exceeded.
#[must_use]
pub fn timeout_layer(timeout: Duration) -> TimeoutLayer {
    TimeoutLayer::with_status_code(StatusCode::REQUEST_TIMEOUT, timeout)
}

/// Standard middleware tuple combining compression, HTTP tracing, and request timeout.
#[must_use]
pub fn standard_layers(
    timeout: Duration,
) -> (
    CompressionLayer,
    TraceLayer<SharedClassifier<ServerErrorsAsFailures>>,
    TimeoutLayer,
) {
    (
        compression_layer(),
        TraceLayer::new_for_http(),
        timeout_layer(timeout),
    )
}

/// Permissive CORS layer for local development or public read-only endpoints.
pub fn cors_permissive() -> CorsLayer {
    CorsLayer::permissive()
}

/// CORS layer restricted to an explicit allowlist of origins.
pub fn cors_restricted(origins: Vec<String>) -> CorsLayer {
    let parsed: Vec<_> = origins
        .into_iter()
        .filter_map(|origin| origin.parse().ok())
        .collect();

    CorsLayer::new()
        .allow_origin(parsed)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers(Any)
}

/// CORS layer allowing `GET` and `POST` from any origin (suitable for webhook endpoints).
pub fn cors_webhook() -> CorsLayer {
    CorsLayer::new()
        .allow_methods([Method::POST, Method::GET])
        .allow_origin(Any)
        .allow_headers(Any)
}
