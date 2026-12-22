//! Async rate-limit storage contract shared by the in-memory and PostgreSQL backends.

use std::{future::Future, pin::Pin};

use crate::limiter::{KeyedRateLimiter, RateLimitDecision, RateLimitError};

/// Boxed future returned by [`RateLimitStore::check_and_consume`].
pub type RateLimitFuture<'a> =
    Pin<Box<dyn Future<Output = Result<RateLimitDecision, RateLimitError>> + Send + 'a>>;

/// Pluggable GCRA rate-limit backend keyed by arbitrary strings.
///
/// Each store owns one quota ([`crate::RateLimitConfig`]). Keys sharing a backend must be unique
/// per quota, for example `"login:{ip}"` and `"signup:{ip}"`.
pub trait RateLimitStore: Send + Sync {
    /// Atomically check `key` against the quota and, when allowed, consume one request.
    fn check_and_consume<'a>(&'a self, key: &'a str) -> RateLimitFuture<'a>;
}

/// The in-memory [`KeyedRateLimiter`] is the single-process store; it never fails.
impl RateLimitStore for KeyedRateLimiter {
    fn check_and_consume<'a>(&'a self, key: &'a str) -> RateLimitFuture<'a> {
        Box::pin(std::future::ready(Ok(self.check(key))))
    }
}
