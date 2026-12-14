# dara-rate-limit

Bounded-memory O(1) amortized GCRA rate limiter, trusted-proxy client IP extraction, and Axum middleware layer.

## Features

- **O(1) amortized GCRA**: exact quota enforcement over arbitrary sliding windows with min-heap expiration and fail-closed `max_tracked_keys` memory caps.
- **Trusted proxy extraction**: `ProxyTrust` (`None`, `LoopbackOnly`, `PrivateAndLoopback`, `Explicit`, `ForwardedHeadersOnly`), IPv4-mapped IPv6 unwrapping, and `/64` IPv6 prefix grouping.
- **Axum middleware**: `rate_limit_middleware` emits `X-RateLimit-Limit`, `X-RateLimit-Remaining`, `X-RateLimit-Reset`, `Retry-After`, and RFC 9457 `429 Too Many Requests` (`application/problem+json`).

## Quick Example

```rust,no_run
use std::{sync::Arc, time::Duration};
use axum::{middleware, routing::post, Router};
use dara_rate_limit::{
    rate_limit_middleware, IpRateLimiter, ProxyTrust, RateLimitConfig, RateLimitState,
};

let cfg = RateLimitConfig::try_new(5, Duration::from_secs(60)).unwrap();
let limiter = Arc::new(IpRateLimiter::new(cfg));
let state = RateLimitState::new(limiter, ProxyTrust::LoopbackOnly);

let _app: Router = Router::new()
    .route("/submit", post(|| async { "ok" }))
    .layer(middleware::from_fn_with_state(state, rate_limit_middleware));
```
