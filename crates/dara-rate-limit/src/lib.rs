#![forbid(unsafe_code)]
//! Bounded-memory O(1) amortized GCRA rate limiter, trusted-proxy client IP extraction,
//! Axum middleware layer, and pluggable async [`RateLimitStore`] backends.

pub mod ip;
pub mod limiter;
pub mod middleware;
pub mod network;
#[cfg(feature = "sqlx-postgres")]
pub mod postgres;
pub mod store;

pub use ip::{
    extract_client_ip, normalize_ip, ClientIp, ClientIpPolicy, ForwardedHeader, ProxyTrust,
};
pub use limiter::{
    IpRateLimiter, KeyedRateLimiter, RateLimitConfig, RateLimitDecision, RateLimitError,
};
pub use middleware::{rate_limit_middleware, MissingIpPolicy, RateLimitState};
pub use network::IpNetwork;
#[cfg(feature = "sqlx-postgres")]
pub use postgres::{PgRateLimitStore, POSTGRES_SCHEMA_SQL};
pub use store::{RateLimitFuture, RateLimitStore};
