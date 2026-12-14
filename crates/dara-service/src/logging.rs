//! Idempotent `tracing-subscriber` initialization and structured HTTP request logging.

use std::time::Instant;

use axum::{extract::Request, http::header, middleware::Next, response::Response};
use tracing::{info, warn, Level};
use tracing_subscriber::{fmt, layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

/// Output formatting mode for [`init_tracing_with`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LogFormat {
    /// Human-readable default `tracing_subscriber::fmt` layout.
    #[default]
    Auto,
    /// Compact single-line layout without module target paths.
    Compact,
    /// Structured JSON lines for centralized log ingestion.
    Json,
}

/// Initialize `tracing-subscriber` using the requested [`LogFormat`] and `RUST_LOG`
/// (defaulting to `INFO`).
///
/// Safe to call multiple times; subsequent calls are no-ops.
pub fn init_tracing_with(format: LogFormat) {
    let filter = EnvFilter::builder()
        .with_default_directive(Level::INFO.into())
        .from_env_lossy();
    let registry = tracing_subscriber::registry().with(filter);
    let _ = match format {
        LogFormat::Auto => registry.with(fmt::layer()).try_init(),
        LogFormat::Compact => registry
            .with(fmt::layer().with_target(false).compact())
            .try_init(),
        LogFormat::Json => registry.with(fmt::layer().json()).try_init(),
    };
}

/// Initialize `tracing-subscriber` with `RUST_LOG` (defaulting to `INFO`).
///
/// Safe to call multiple times; subsequent calls are no-ops.
pub fn init_tracing() {
    init_tracing_with(LogFormat::Auto);
}

/// Initialize compact `tracing-subscriber` formatting without module targets.
///
/// Safe to call multiple times; subsequent calls are no-ops.
pub fn init_tracing_compact() {
    init_tracing_with(LogFormat::Compact);
}

/// Initialize JSON `tracing-subscriber` output suitable for structured log ingestion.
///
/// Safe to call multiple times; subsequent calls are no-ops.
pub fn init_tracing_json() {
    init_tracing_with(LogFormat::Json);
}

const BOT_PATTERNS: &[&str] = &[
    "bot",
    "crawler",
    "spider",
    "scraper",
    "curl",
    "wget",
    "httpx",
    "googlebot",
    "bingbot",
    "claudebot",
    "gptbot",
    "headlesschrome",
    "playwright",
    "lighthouse",
    "uptimerobot",
    "probe",
];

const STATIC_EXTENSIONS: &[&str] = &[
    ".js", ".css", ".png", ".jpg", ".jpeg", ".gif", ".svg", ".ico", ".woff", ".woff2", ".ttf",
    ".map", ".webp", ".avif", ".pdf",
];

/// Returns `true` when `user_agent` matches common automated crawlers or health probes.
#[must_use]
pub fn is_bot_user_agent(user_agent: &str) -> bool {
    let lower = user_agent.to_ascii_lowercase();
    BOT_PATTERNS.iter().any(|pattern| lower.contains(pattern))
}

/// Returns `true` for health/readiness probes and static asset paths that should not
/// clutter application request logs.
#[must_use]
pub fn should_skip_logged_path(path: &str) -> bool {
    if matches!(
        path,
        "/health"
            | "/live"
            | "/readyz"
            | "/health/live"
            | "/health/ready"
            | "/favicon.ico"
            | "/robots.txt"
            | "/sitemap.xml"
    ) {
        return true;
    }
    if path.starts_with("/assets/") || path.starts_with("/static/") || path.starts_with("/_app/") {
        return true;
    }
    STATIC_EXTENSIONS.iter().any(|ext| path.ends_with(ext))
}

/// Structured HTTP request logging middleware for Axum (`axum::middleware::from_fn(log_requests)`).
///
/// Skips probe and static asset paths automatically and records `method`, `path`,
/// `status`, `latency_ms`, and `is_bot`.
pub async fn log_requests(req: Request, next: Next) -> Response {
    let path = req.uri().path().to_string();
    if should_skip_logged_path(&path) {
        return next.run(req).await;
    }

    let method = req.method().clone();
    let is_bot = req
        .headers()
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(is_bot_user_agent);

    let start = Instant::now();
    let response = next.run(req).await;
    let latency_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
    let status = response.status().as_u16();

    if status >= 500 {
        warn!(%method, %path, status, latency_ms, is_bot, "HTTP request failed");
    } else {
        info!(%method, %path, status, latency_ms, is_bot, "HTTP request completed");
    }

    response
}
