//! PostgreSQL [`RateLimitStore`] backend (enabled via the `sqlx-postgres` Cargo feature).
//!
//! The store keeps one GCRA theoretical arrival time (`tat`) per key, so every replica sharing
//! the database enforces one quota using the database clock. A row whose `tat` has passed carries
//! no state and is equivalent to a missing row.

use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use sqlx::PgPool;

use crate::{
    limiter::{RateLimitConfig, RateLimitError},
    store::{RateLimitFuture, RateLimitStore},
};

/// Embeddable DDL creating the `dara_rate_limit` table and its expiry index.
pub const POSTGRES_SCHEMA_SQL: &str = r"
CREATE TABLE IF NOT EXISTS dara_rate_limit (
    bucket_key TEXT PRIMARY KEY,
    tat TIMESTAMPTZ NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_dara_rate_limit_tat ON dara_rate_limit (tat);
";

/// Checks between two opportunistic sweeps of expired rows.
const SWEEP_EVERY: u64 = 256;

/// Most expired rows one sweep deletes. Each check inserts at most one row, so sweeping up to
/// four times that many keeps the expired backlog bounded.
const SWEEP_BATCH: i64 = 1024;

/// One statement: sweep expired rows of other keys, then admit `$1` with an atomic upsert.
///
/// `$2` is the emission interval and `$3` the window, both in microseconds; `$4` caps the sweep.
/// `ahead_us` is how far the key's theoretical arrival time lies ahead of `now()`: after the
/// update when admitted, or before it when rejected.
const CHECK_SQL: &str = r"
WITH swept AS (
    DELETE FROM dara_rate_limit
    WHERE bucket_key IN (
        SELECT bucket_key FROM dara_rate_limit
        WHERE tat < now() AND bucket_key <> $1
        LIMIT $4
        FOR UPDATE SKIP LOCKED
    )
),
admitted AS (
    INSERT INTO dara_rate_limit AS rl (bucket_key, tat)
    VALUES ($1, now() + $2 * interval '1 microsecond')
    ON CONFLICT (bucket_key) DO UPDATE
    SET tat = GREATEST(rl.tat, now()) + $2 * interval '1 microsecond'
    WHERE GREATEST(rl.tat, now()) + $2 * interval '1 microsecond'
        <= now() + $3 * interval '1 microsecond'
    RETURNING tat
)
SELECT
    EXISTS (SELECT 1 FROM admitted) AS allowed,
    (EXTRACT(EPOCH FROM GREATEST(
        COALESCE(
            (SELECT tat FROM admitted),
            (SELECT tat FROM dara_rate_limit WHERE bucket_key = $1)
        ),
        now()
    ) - now()) * 1000000)::bigint AS ahead_us
";

/// PostgreSQL-backed [`RateLimitStore`] shared by every replica using the same database.
///
/// Unlike [`crate::KeyedRateLimiter`], `max_tracked_keys` is not enforced; expired rows are
/// swept opportunistically during checks, and [`Self::prune_expired`] removes all of them.
#[derive(Debug)]
pub struct PgRateLimitStore {
    pool: PgPool,
    config: RateLimitConfig,
    checks: AtomicU64,
}

impl PgRateLimitStore {
    /// Wrap an existing [`PgPool`] and enforce `config` for every key.
    #[must_use]
    pub fn new(pool: PgPool, config: RateLimitConfig) -> Self {
        Self {
            pool,
            config,
            checks: AtomicU64::new(0),
        }
    }

    /// Borrow the underlying [`PgPool`].
    #[must_use]
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Borrow the enforced [`RateLimitConfig`].
    #[must_use]
    pub const fn config(&self) -> &RateLimitConfig {
        &self.config
    }

    /// Create the `dara_rate_limit` table and index ([`POSTGRES_SCHEMA_SQL`]) if missing.
    pub async fn ensure_schema(&self) -> Result<(), RateLimitError> {
        sqlx::raw_sql(POSTGRES_SCHEMA_SQL)
            .execute(&self.pool)
            .await
            .map(drop)
            .map_err(backend_error)
    }

    /// Delete every expired row and return how many were removed.
    pub async fn prune_expired(&self) -> Result<u64, RateLimitError> {
        sqlx::query("DELETE FROM dara_rate_limit WHERE tat < now()")
            .execute(&self.pool)
            .await
            .map(|done| done.rows_affected())
            .map_err(backend_error)
    }
}

impl RateLimitStore for PgRateLimitStore {
    fn check_and_consume<'a>(&'a self, key: &'a str) -> RateLimitFuture<'a> {
        Box::pin(async move {
            let sweep_limit = if self.checks.fetch_add(1, Ordering::Relaxed) % SWEEP_EVERY == 0 {
                SWEEP_BATCH
            } else {
                0
            };
            let slot_us = micros(self.config.slot_duration());
            let (allowed, ahead_us): (bool, i64) = sqlx::query_as(CHECK_SQL)
                .bind(key)
                .bind(slot_us)
                .bind(micros(self.config.window))
                .bind(sweep_limit)
                .fetch_one(&self.pool)
                .await
                .map_err(backend_error)?;
            let ahead = Duration::from_micros(u64::try_from(ahead_us).unwrap_or(0));
            if allowed {
                return Ok(self.config.allowed(ahead));
            }
            let slot = Duration::from_micros(u64::try_from(slot_us).unwrap_or(u64::MAX));
            Ok(self.config.limited(ahead.saturating_add(slot)))
        })
    }
}

/// Whole microseconds in `duration`, rounded up so a quota is never looser than configured.
fn micros(duration: Duration) -> i64 {
    i64::try_from(duration.as_nanos().div_ceil(1_000)).unwrap_or(i64::MAX)
}

fn backend_error(err: sqlx::Error) -> RateLimitError {
    RateLimitError::Backend(err.to_string())
}
