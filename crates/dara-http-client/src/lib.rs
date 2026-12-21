#![forbid(unsafe_code)]
//! Shared outbound HTTP client configuration, retry policy, bounded response reader,
//! SSRF-safe URL/IP validation, and request-correlation header propagation helpers.

pub mod ssrf;

pub use ssrf::{
    build_ssrf_safe_client, is_non_global_ip, resolve_and_validate_url, validate_ip,
    validate_resolved_ips, validate_url, SsrfError, SsrfPolicy,
};

use std::time::Duration;

use bytes::Bytes;
use http::{
    header::{HeaderMap, HeaderName, HeaderValue, RETRY_AFTER},
    StatusCode,
};
use thiserror::Error;

/// Canonical correlation header name (`x-request-id`).
pub const REQUEST_ID_HEADER: &str = "x-request-id";
/// W3C Trace Context header name (`traceparent`).
pub const TRACEPARENT_HEADER: &str = "traceparent";

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const DEFAULT_MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
const DEFAULT_USER_AGENT: &str = "dara-http-client/0.1";

/// Errors returned by outbound HTTP helpers.
#[derive(Debug, Error)]
pub enum HttpClientError {
    /// Underlying HTTP transport or body stream failure.
    #[error("HTTP transport error: {0}")]
    Transport(#[from] reqwest::Error),
    /// Invalid header name or header value.
    #[error("invalid HTTP header: {0}")]
    InvalidHeader(String),
    /// Upstream response exceeded `max_bytes`.
    #[error("response payload of {actual_bytes} bytes exceeds limit of {limit_bytes} bytes")]
    ResponseTooLarge {
        limit_bytes: usize,
        actual_bytes: usize,
    },
}

/// Outbound HTTP retry configuration for transient `429` and `502`/`503`/`504` responses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    pub max_retries: u32,
    pub base_delay: Duration,
    pub max_delay: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_retries: 2,
            base_delay: Duration::from_millis(50),
            max_delay: Duration::from_secs(2),
        }
    }
}

impl RetryPolicy {
    /// Disable automatic retries (`max_retries = 0`).
    #[must_use]
    pub const fn none() -> Self {
        Self {
            max_retries: 0,
            base_delay: Duration::ZERO,
            max_delay: Duration::ZERO,
        }
    }

    /// Set the maximum retry attempts (excluding the initial request).
    #[must_use]
    pub const fn with_max_retries(mut self, max_retries: u32) -> Self {
        self.max_retries = max_retries;
        self
    }

    /// Set the initial exponential backoff delay for retry attempt `0`.
    #[must_use]
    pub const fn with_base_delay(mut self, base_delay: Duration) -> Self {
        self.base_delay = base_delay;
        self
    }

    /// Cap calculated backoff or `Retry-After` delays to `max_delay`.
    #[must_use]
    pub const fn with_max_delay(mut self, max_delay: Duration) -> Self {
        self.max_delay = max_delay;
        self
    }

    /// Returns `true` for transient upstream statuses (`429`, `502`, `503`, `504`).
    #[must_use]
    pub const fn is_retryable_status(status: StatusCode) -> bool {
        matches!(
            status,
            StatusCode::TOO_MANY_REQUESTS
                | StatusCode::BAD_GATEWAY
                | StatusCode::SERVICE_UNAVAILABLE
                | StatusCode::GATEWAY_TIMEOUT
        )
    }

    /// Compute delay for zero-based `attempt`, honoring `retry_after` when supplied.
    #[must_use]
    pub fn delay_for_attempt(&self, attempt: u32, retry_after: Option<Duration>) -> Duration {
        let shift = attempt.min(16);
        let computed = self.base_delay.saturating_mul(1u32 << shift);
        let candidate = match retry_after {
            Some(server_delay) => server_delay,
            None => computed,
        };
        candidate.min(self.max_delay)
    }
}

/// Parse integer delta-seconds from an HTTP `Retry-After` header when present.
#[must_use]
pub fn parse_retry_after(headers: &HeaderMap) -> Option<Duration> {
    headers
        .get(RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .and_then(|raw| raw.parse::<u64>().ok())
        .map(Duration::from_secs)
}

/// Builder configuration for a shared pooled [`reqwest::Client`].
#[derive(Debug, Clone)]
pub struct HttpClientConfig {
    pub timeout: Duration,
    pub connect_timeout: Duration,
    pub max_response_bytes: usize,
    pub user_agent: String,
    pub default_headers: HeaderMap,
}

impl Default for HttpClientConfig {
    fn default() -> Self {
        Self::new()
    }
}

impl HttpClientConfig {
    /// Create configuration with sensible production defaults (`30s` timeout, `10s` connect, `4 MiB` limit).
    #[must_use]
    pub fn new() -> Self {
        Self {
            timeout: DEFAULT_TIMEOUT,
            connect_timeout: DEFAULT_CONNECT_TIMEOUT,
            max_response_bytes: DEFAULT_MAX_RESPONSE_BYTES,
            user_agent: DEFAULT_USER_AGENT.to_string(),
            default_headers: HeaderMap::new(),
        }
    }

    /// Override overall request timeout.
    #[must_use]
    pub const fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Override TCP/TLS connect timeout.
    #[must_use]
    pub const fn with_connect_timeout(mut self, connect_timeout: Duration) -> Self {
        self.connect_timeout = connect_timeout;
        self
    }

    /// Override default maximum response payload byte limit.
    #[must_use]
    pub fn with_max_response_bytes(mut self, max_bytes: usize) -> Self {
        self.max_response_bytes = max_bytes.max(1);
        self
    }

    /// Override the `User-Agent` header sent by built clients.
    #[must_use]
    pub fn with_user_agent(mut self, user_agent: impl Into<String>) -> Self {
        self.user_agent = user_agent.into();
        self
    }

    /// Attach a default HTTP header included on all requests built with this client.
    pub fn with_default_header(mut self, name: &str, value: &str) -> Result<Self, HttpClientError> {
        let hdr_name = HeaderName::from_bytes(name.as_bytes())
            .map_err(|e| HttpClientError::InvalidHeader(e.to_string()))?;
        let hdr_val = HeaderValue::from_str(value)
            .map_err(|e| HttpClientError::InvalidHeader(e.to_string()))?;
        self.default_headers.insert(hdr_name, hdr_val);
        Ok(self)
    }

    /// Build a pooled [`reqwest::Client`] suitable for sharing across `dara-*` clients.
    pub fn build_client(&self) -> Result<reqwest::Client, HttpClientError> {
        reqwest::Client::builder()
            .timeout(self.timeout)
            .connect_timeout(self.connect_timeout)
            .user_agent(&self.user_agent)
            .default_headers(self.default_headers.clone())
            .build()
            .map_err(HttpClientError::from)
    }
}

/// Execute `make_request` and retry transient HTTP statuses according to `policy`.
pub async fn send_with_retry<F>(
    policy: &RetryPolicy,
    make_request: F,
) -> Result<reqwest::Response, HttpClientError>
where
    F: Fn() -> reqwest::RequestBuilder,
{
    send_with_retry_dyn(policy, &make_request).await
}

async fn send_with_retry_dyn(
    policy: &RetryPolicy,
    make_request: &dyn Fn() -> reqwest::RequestBuilder,
) -> Result<reqwest::Response, HttpClientError> {
    let mut attempt = 0u32;
    loop {
        let resp = make_request().send().await?;
        if RetryPolicy::is_retryable_status(resp.status()) && attempt < policy.max_retries {
            let delay = policy.delay_for_attempt(attempt, parse_retry_after(resp.headers()));
            tokio::time::sleep(delay).await;
            attempt = attempt.saturating_add(1);
            continue;
        }
        return Ok(resp);
    }
}

/// Stream an HTTP response body while enforcing an upper bound of `max_bytes`.
pub async fn read_bounded_bytes(
    mut resp: reqwest::Response,
    max_bytes: usize,
) -> Result<Bytes, HttpClientError> {
    if let Some(content_len) = resp.content_length() {
        let actual = usize::try_from(content_len).unwrap_or(usize::MAX);
        if actual > max_bytes {
            return Err(HttpClientError::ResponseTooLarge {
                limit_bytes: max_bytes,
                actual_bytes: actual,
            });
        }
    }
    let mut buf = Vec::new();
    while let Some(chunk) = resp.chunk().await? {
        let next_len = buf.len().saturating_add(chunk.len());
        if next_len > max_bytes {
            return Err(HttpClientError::ResponseTooLarge {
                limit_bytes: max_bytes,
                actual_bytes: next_len,
            });
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(Bytes::from(buf))
}

fn validate_non_empty_header(raw: &str) -> Result<HeaderValue, HttpClientError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(HttpClientError::InvalidHeader(
            "correlation header value cannot be empty".to_string(),
        ));
    }
    HeaderValue::from_str(trimmed).map_err(|_| {
        HttpClientError::InvalidHeader("correlation header contains invalid bytes".to_string())
    })
}

/// Insert valid `x-request-id` and `traceparent` headers into `headers`.
pub fn inject_correlation_headers(
    headers: &mut HeaderMap,
    request_id: Option<&str>,
    traceparent: Option<&str>,
) -> Result<(), HttpClientError> {
    if let Some(req_id) = request_id {
        let val = validate_non_empty_header(req_id)?;
        headers.insert(HeaderName::from_static(REQUEST_ID_HEADER), val);
    }
    if let Some(tp) = traceparent {
        let val = validate_non_empty_header(tp)?;
        headers.insert(HeaderName::from_static(TRACEPARENT_HEADER), val);
    }
    Ok(())
}
