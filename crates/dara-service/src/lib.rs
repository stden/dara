#![forbid(unsafe_code)]
//! Reusable HTTP service primitives for Axum backends.
//!
//! Combines graceful server bootstrap, `/health` + `/live` + `/readyz` probes,
//! RFC 9457 [`ProblemDetails`] errors, panic containment, structured request
//! logging, and constant-time [`BearerAuth`] middleware.

pub mod auth;
pub mod bootstrap;
pub mod error;
pub mod health;
pub mod logging;
pub mod middleware;

pub use auth::{
    constant_time_eq_str, extract_bearer_header, AuthRealm, BearerAuth, BearerSubject, BearerToken,
};
pub use bootstrap::{
    bind_tcp_listener, serve, serve_on_port, serve_on_port_with_connect_info,
    serve_with_connect_info, serve_with_connect_info_and_shutdown, serve_with_shutdown,
    shutdown_signal, wait_for_shutdown, BootstrapError, HttpBind,
};
pub use error::{catch_panic_layer, panic_response, ApiError, ProblemDetails, PROBLEM_JSON};
pub use health::{
    health_handler, health_router, health_router_with, liveness_handler, liveness_router,
    probes_router, readiness_router, CheckCriticality, DependencyStatus, HealthResponse,
    HealthStatus, LivenessResponse, LivenessStatus, ReadinessRegistry, ReadinessResponse,
    SimpleHealthResponse, SimpleHealthStatus,
};
pub use logging::{
    init_tracing, init_tracing_compact, init_tracing_json, init_tracing_with, is_bot_user_agent,
    log_requests, should_skip_logged_path, LogFormat,
};
pub use middleware::{
    body_limit_layer, compression_layer, cors_layer, cors_permissive, cors_restricted,
    cors_webhook, standard_layers, timeout_layer, CorsPolicy,
};
