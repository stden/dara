#![forbid(unsafe_code)]
//! Bounded-memory O(1) amortized GCRA rate limiter, trusted-proxy client IP extraction,
//! and Axum middleware layer.

pub mod ip;
pub mod limiter;
pub mod middleware;

pub use ip::{extract_client_ip, normalize_ip, ClientIp, ProxyTrust};
pub use limiter::{
    IpRateLimiter, KeyedRateLimiter, RateLimitConfig, RateLimitDecision, RateLimitError,
};
pub use middleware::{rate_limit_middleware, MissingIpPolicy, RateLimitState};
