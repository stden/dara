//! Confirmation and sliding-window rate-limit guard for mutating MCP tools.

use std::{
    collections::VecDeque,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use thiserror::Error;

/// Configuration for [`WriteGuard`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WriteGuardConfig {
    /// Maximum operations permitted within `window` (default `10`).
    pub max_operations: usize,
    /// Sliding rate-limit window duration (default `60s`).
    pub window: Duration,
    /// Maximum allowed character length for payload text (default `4000`).
    pub max_chars: usize,
}

impl Default for WriteGuardConfig {
    fn default() -> Self {
        Self {
            max_operations: 10,
            window: Duration::from_secs(60),
            max_chars: 4000,
        }
    }
}

/// Errors returned when [`WriteGuard`] blocks a mutating MCP tool invocation.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum WriteGuardError {
    /// Caller did not set `confirmed = true` after showing the preview to the user.
    #[error("explicit user confirmation (confirmed=true) is required for write operations")]
    ConfirmationRequired,
    /// Payload text was empty or whitespace-only.
    #[error("write payload cannot be empty")]
    EmptyInput,
    /// Payload exceeded `max_chars`.
    #[error("write payload length ({actual} chars) exceeds limit of {max_chars} chars")]
    InputTooLong { actual: usize, max_chars: usize },
    /// Sliding-window quota exhausted.
    #[error("rate limit exceeded: at most {max_operations} write operations per {window_secs}s")]
    RateLimited {
        max_operations: usize,
        window_secs: u64,
    },
}

/// Protects mutating MCP tools against unconfirmed writes and runaway agent loops.
#[derive(Debug)]
pub struct WriteGuard {
    config: WriteGuardConfig,
    timestamps: VecDeque<Instant>,
    last_operation_id: u64,
}

impl Default for WriteGuard {
    fn default() -> Self {
        Self::new(WriteGuardConfig::default())
    }
}

impl WriteGuard {
    /// Create a [`WriteGuard`] with explicit limits.
    #[must_use]
    pub fn new(config: WriteGuardConfig) -> Self {
        Self {
            config,
            timestamps: VecDeque::new(),
            last_operation_id: 0,
        }
    }

    /// Validate confirmation and payload constraints, then record an operation at `now`
    /// if within the sliding-window rate limit.
    ///
    /// Returns a strictly monotonically increasing operation ID on success.
    pub fn check_and_record(
        &mut self,
        payload: &str,
        confirmed: bool,
        now: Instant,
    ) -> Result<u64, WriteGuardError> {
        self.validate_payload(payload, confirmed)?;
        if !self.try_acquire(now) {
            return Err(WriteGuardError::RateLimited {
                max_operations: self.config.max_operations,
                window_secs: self.config.window.as_secs(),
            });
        }
        Ok(self.next_operation_id())
    }

    /// Validate confirmation flag and payload length without consuming rate-limit quota.
    pub fn validate_payload(&self, payload: &str, confirmed: bool) -> Result<(), WriteGuardError> {
        if !confirmed {
            return Err(WriteGuardError::ConfirmationRequired);
        }
        if payload.trim().is_empty() {
            return Err(WriteGuardError::EmptyInput);
        }
        let count = payload.chars().count();
        if count > self.config.max_chars {
            return Err(WriteGuardError::InputTooLong {
                actual: count,
                max_chars: self.config.max_chars,
            });
        }
        Ok(())
    }

    /// Attempt to consume one rate-limit slot at `now`.
    pub fn try_acquire(&mut self, now: Instant) -> bool {
        while let Some(&oldest) = self.timestamps.front() {
            if now.saturating_duration_since(oldest) < self.config.window {
                break;
            }
            self.timestamps.pop_front();
        }
        if self.timestamps.len() >= self.config.max_operations {
            return false;
        }
        self.timestamps.push_back(now);
        true
    }

    /// Generate a strictly increasing client-side operation/correlation ID.
    pub fn next_operation_id(&mut self) -> u64 {
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
            .unwrap_or(0);
        let candidate = self.last_operation_id.saturating_add(1);
        self.last_operation_id = now_ms.max(candidate);
        self.last_operation_id
    }
}
