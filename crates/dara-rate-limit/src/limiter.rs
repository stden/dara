//! Bounded-memory O(1) amortized GCRA rate limiter.

use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashMap},
    num::NonZeroU32,
    sync::Mutex,
    time::{Duration, Instant},
};

use thiserror::Error;

use crate::ip::ClientIp;

const DEFAULT_MAX_TRACKED_KEYS: usize = 10_000;

/// Configuration, validation, and storage errors produced by `dara-rate-limit`.
#[derive(Debug, Error)]
pub enum RateLimitError {
    #[error("invalid rate-limit configuration: {0}")]
    InvalidConfig(String),
    /// A [`crate::RateLimitStore`] backend (for example PostgreSQL) failed.
    #[error("rate-limit store backend failed: {0}")]
    Backend(String),
}

/// Validated GCRA rate-limit quota and memory cap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateLimitConfig {
    pub max_requests: NonZeroU32,
    pub window: Duration,
    pub max_tracked_keys: usize,
    pub ipv6_prefix_grouping: bool,
}

impl RateLimitConfig {
    /// Construct a validated quota allowing up to `max_requests` per `window`.
    pub fn try_new(max_requests: u32, window: Duration) -> Result<Self, RateLimitError> {
        let Some(max_requests) = NonZeroU32::new(max_requests) else {
            return Err(RateLimitError::InvalidConfig(
                "max_requests must be at least 1".to_string(),
            ));
        };
        if window.is_zero() {
            return Err(RateLimitError::InvalidConfig(
                "window duration must be positive".to_string(),
            ));
        }
        Ok(Self {
            max_requests,
            window,
            max_tracked_keys: DEFAULT_MAX_TRACKED_KEYS,
            ipv6_prefix_grouping: true,
        })
    }

    /// Cap the number of distinct active keys held in memory simultaneously (fail-closed when full).
    pub fn with_max_tracked_keys(mut self, max_keys: usize) -> Result<Self, RateLimitError> {
        if max_keys == 0 {
            return Err(RateLimitError::InvalidConfig(
                "max_tracked_keys must be at least 1".to_string(),
            ));
        }
        self.max_tracked_keys = max_keys;
        Ok(self)
    }

    /// Toggle whether IPv6 addresses are grouped into `/64` rate-limit buckets (default `true`).
    #[must_use]
    pub const fn with_ipv6_prefix_grouping(mut self, enabled: bool) -> Self {
        self.ipv6_prefix_grouping = enabled;
        self
    }

    /// GCRA emission interval: the time one request occupies inside the window.
    pub(crate) fn slot_duration(&self) -> Duration {
        let nanos = (self.window.as_nanos() / u128::from(self.max_requests.get())).max(1);
        Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX))
    }

    /// Decision for an admitted request whose new theoretical arrival time is `reset_after` ahead.
    pub(crate) fn allowed(&self, reset_after: Duration) -> RateLimitDecision {
        let limit = self.max_requests.get();
        RateLimitDecision::Allowed {
            limit,
            remaining: compute_remaining(limit, self.window, self.slot_duration(), reset_after),
            reset_after,
        }
    }

    /// Decision for a rejected request whose theoretical arrival time would be `reset_after` ahead.
    pub(crate) fn limited(&self, reset_after: Duration) -> RateLimitDecision {
        RateLimitDecision::Limited {
            limit: self.max_requests.get(),
            retry_after: reset_after
                .saturating_sub(self.window)
                .max(Duration::from_millis(1)),
        }
    }
}

/// Outcome of a rate-limit admission check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateLimitDecision {
    Allowed {
        limit: u32,
        remaining: u32,
        reset_after: Duration,
    },
    Limited {
        limit: u32,
        retry_after: Duration,
    },
}

struct LimiterState {
    tat: HashMap<String, Instant>,
    expiry: BinaryHeap<Reverse<(Instant, String)>>,
}

/// Thread-safe, bounded-memory GCRA limiter keyed by arbitrary string identifiers.
pub struct KeyedRateLimiter {
    config: RateLimitConfig,
    slot: Duration,
    state: Mutex<LimiterState>,
}

impl KeyedRateLimiter {
    /// Construct a new [`KeyedRateLimiter`].
    #[must_use]
    pub fn new(config: RateLimitConfig) -> Self {
        let slot = config.slot_duration();
        Self {
            config,
            slot,
            state: Mutex::new(LimiterState {
                tat: HashMap::new(),
                expiry: BinaryHeap::new(),
            }),
        }
    }

    /// Borrow the underlying [`RateLimitConfig`].
    #[must_use]
    pub const fn config(&self) -> &RateLimitConfig {
        &self.config
    }

    /// Current number of tracked active keys.
    #[must_use]
    pub fn tracked_keys(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .tat
            .len()
    }

    /// Evaluate and consume 1 token for `key` at timestamp `now`.
    #[must_use]
    pub fn check_at(&self, key: &str, now: Instant) -> RateLimitDecision {
        let limit = self.config.max_requests.get();
        let cap = self.config.max_tracked_keys.max(1);
        let window = self.config.window;
        let slot = self.slot;

        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        if let Some(&current_tat) = state.tat.get(key) {
            let new_tat = current_tat.max(now) + slot;
            let reset_after = new_tat.saturating_duration_since(now);
            if reset_after > window {
                return self.config.limited(reset_after);
            }
            state.tat.insert(key.to_string(), new_tat);
            state.expiry.push(Reverse((new_tat, key.to_string())));
            if state.expiry.len() > cap * 2 {
                let mut rebuilt = BinaryHeap::with_capacity(state.tat.len());
                for (k, &tat) in &state.tat {
                    rebuilt.push(Reverse((tat, k.clone())));
                }
                state.expiry = rebuilt;
            }
            return self.config.allowed(reset_after);
        }

        while let Some(Reverse((exp, expired_key))) = state.expiry.peek().cloned() {
            if state.tat.len() < cap || exp > now {
                break;
            }
            state.expiry.pop();
            if state.tat.get(&expired_key).copied() == Some(exp) {
                state.tat.remove(&expired_key);
            }
        }

        if state.tat.len() >= cap {
            return RateLimitDecision::Limited {
                limit,
                retry_after: Duration::from_secs(1),
            };
        }

        let new_tat = now + slot;
        let key_owned = key.to_string();
        state.tat.insert(key_owned.clone(), new_tat);
        state.expiry.push(Reverse((new_tat, key_owned)));
        let remaining = limit.saturating_sub(1);
        RateLimitDecision::Allowed {
            limit,
            remaining,
            reset_after: slot,
        }
    }

    /// Evaluate and consume 1 token for `key` using `Instant::now()`.
    #[must_use]
    pub fn check(&self, key: &str) -> RateLimitDecision {
        self.check_at(key, Instant::now())
    }
}

fn compute_remaining(limit: u32, window: Duration, slot: Duration, reset_after: Duration) -> u32 {
    let slack_nanos = window.saturating_sub(reset_after).as_nanos();
    let slot_nanos = slot.as_nanos().max(1);
    let rem = u32::try_from(slack_nanos / slot_nanos).unwrap_or(limit);
    rem.min(limit)
}

/// IP-aware rate limiter wrapping [`KeyedRateLimiter`] with `/64` IPv6 prefix grouping.
pub struct IpRateLimiter {
    inner: KeyedRateLimiter,
}

impl IpRateLimiter {
    /// Construct a new [`IpRateLimiter`].
    #[must_use]
    pub fn new(config: RateLimitConfig) -> Self {
        Self {
            inner: KeyedRateLimiter::new(config),
        }
    }

    /// Borrow the underlying [`RateLimitConfig`].
    #[must_use]
    pub const fn config(&self) -> &RateLimitConfig {
        self.inner.config()
    }

    /// Evaluate and consume 1 request for `ip` at timestamp `now`.
    #[must_use]
    pub fn check_ip_at(&self, ip: ClientIp, now: Instant) -> RateLimitDecision {
        let bucket = ip.bucket_key(self.inner.config().ipv6_prefix_grouping);
        self.inner.check_at(&bucket, now)
    }

    /// Evaluate and consume 1 request for `ip` using `Instant::now()`.
    #[must_use]
    pub fn check_ip(&self, ip: ClientIp) -> RateLimitDecision {
        self.check_ip_at(ip, Instant::now())
    }
}
