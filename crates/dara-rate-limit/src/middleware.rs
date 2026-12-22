//! Axum rate-limiting middleware emitting standard `X-RateLimit-*`, `Retry-After`, and RFC 9457 `429` JSON.

use std::{net::SocketAddr, sync::Arc};

use axum::{
    extract::{ConnectInfo, Request, State},
    http::{header, HeaderValue, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;

use crate::{
    ip::{ClientIpPolicy, ProxyTrust},
    limiter::{IpRateLimiter, RateLimitDecision},
};

/// Behavior when neither `ConnectInfo<SocketAddr>` nor a trusted forwarded header yields an IP.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MissingIpPolicy {
    /// Count all unidentified callers against one shared fallback bucket.
    #[default]
    SharedBucket,
    /// Skip rate limiting when no client IP can be determined.
    Allow,
    /// Fail closed with `400 Bad Request` when no client IP can be determined.
    Reject,
}

/// Shared Axum state for [`rate_limit_middleware`].
#[derive(Clone)]
pub struct RateLimitState {
    limiter: Arc<IpRateLimiter>,
    client_ip: ClientIpPolicy,
    missing_ip_policy: MissingIpPolicy,
}

impl RateLimitState {
    /// Construct a middleware state combining an [`IpRateLimiter`] and a [`ProxyTrust`] policy.
    #[must_use]
    pub fn new(limiter: Arc<IpRateLimiter>, trust: ProxyTrust) -> Self {
        Self {
            limiter,
            client_ip: ClientIpPolicy::new(trust),
            missing_ip_policy: MissingIpPolicy::SharedBucket,
        }
    }

    /// Replace the client IP policy (proxy trust and forwarded headers) set by [`Self::new`].
    #[must_use]
    pub fn with_client_ip_policy(mut self, policy: ClientIpPolicy) -> Self {
        self.client_ip = policy;
        self
    }

    /// Override how requests with no determinable client IP are handled.
    #[must_use]
    pub const fn with_missing_ip_policy(mut self, policy: MissingIpPolicy) -> Self {
        self.missing_ip_policy = policy;
        self
    }
}

fn ceiling_seconds(d: std::time::Duration) -> u64 {
    let secs = d.as_secs();
    if d.subsec_nanos() > 0 {
        secs.saturating_add(1)
    } else {
        secs.max(1)
    }
}

fn attach_limit_headers(resp: &mut Response, limit: u32, remaining: u32, reset_secs: u64) {
    let headers = resp.headers_mut();
    headers.insert("x-ratelimit-limit", HeaderValue::from(limit));
    headers.insert("x-ratelimit-remaining", HeaderValue::from(remaining));
    headers.insert("x-ratelimit-reset", HeaderValue::from(reset_secs));
}

/// Axum middleware function enforcing [`RateLimitState`].
pub async fn rate_limit_middleware(
    State(state): State<RateLimitState>,
    req: Request,
    next: Next,
) -> Response {
    let peer = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0);
    let decision = match state.client_ip.extract(peer, req.headers()) {
        Some(ip) => state.limiter.check_ip(ip),
        None => match state.missing_ip_policy {
            MissingIpPolicy::Allow => return next.run(req).await,
            MissingIpPolicy::Reject => {
                return (
                    StatusCode::BAD_REQUEST,
                    [(header::CONTENT_TYPE, "application/problem+json")],
                    Json(json!({
                        "type": "about:blank",
                        "title": "Bad Request",
                        "status": 400,
                        "detail": "client address could not be determined",
                    })),
                )
                    .into_response();
            }
            MissingIpPolicy::SharedBucket => state
                .limiter
                .check_ip(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED).into()),
        },
    };

    match decision {
        RateLimitDecision::Allowed {
            limit,
            remaining,
            reset_after,
        } => {
            let mut resp = next.run(req).await;
            attach_limit_headers(&mut resp, limit, remaining, ceiling_seconds(reset_after));
            resp
        }
        RateLimitDecision::Limited { limit, retry_after } => {
            let retry_secs = ceiling_seconds(retry_after);
            tracing::warn!(limit, retry_secs, "HTTP request rate limited");
            let mut resp = (
                StatusCode::TOO_MANY_REQUESTS,
                [(header::CONTENT_TYPE, "application/problem+json")],
                Json(json!({
                    "type": "about:blank",
                    "title": "Too Many Requests",
                    "status": 429,
                    "detail": format!("rate limit exceeded; retry in {retry_secs}s"),
                })),
            )
                .into_response();
            resp.headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from(retry_secs));
            attach_limit_headers(&mut resp, limit, 0, retry_secs);
            resp
        }
    }
}
