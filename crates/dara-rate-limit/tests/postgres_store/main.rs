#![cfg(feature = "sqlx-postgres")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod harness;

use std::{sync::Arc, time::Duration};

use dara_rate_limit::{
    PgRateLimitStore, RateLimitConfig, RateLimitDecision, RateLimitError, RateLimitStore,
    POSTGRES_SCHEMA_SQL,
};
use harness::TestPg;
use sqlx::PgPool;

fn quota(max_requests: u32, window_secs: u64) -> RateLimitConfig {
    RateLimitConfig::try_new(max_requests, Duration::from_secs(window_secs)).unwrap()
}

async fn row_count(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM dara_rate_limit")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn insert_expired(pool: &PgPool, key: &str) {
    sqlx::query(
        "INSERT INTO dara_rate_limit (bucket_key, tat) VALUES ($1, now() - interval '1 hour')",
    )
    .bind(key)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_store_enforces_gcra_quota_and_bounds_expired_rows() {
    let pg = TestPg::start().await;
    let store = PgRateLimitStore::new(pg.pool.clone(), quota(3, 60));
    assert!(POSTGRES_SCHEMA_SQL.contains("dara_rate_limit"));
    assert!(format!("{store:?}").contains("PgRateLimitStore"));
    assert!(!store.pool().is_closed());
    assert_eq!(store.config().max_requests.get(), 3);

    // Missing table: every query surfaces a backend error instead of panicking.
    assert!(matches!(
        store.check_and_consume("alice").await,
        Err(RateLimitError::Backend(_))
    ));
    assert!(matches!(
        store.prune_expired().await,
        Err(RateLimitError::Backend(_))
    ));

    store.ensure_schema().await.unwrap();
    store.ensure_schema().await.unwrap();

    // A fresh store sweeps on its first check: expired rows of other keys disappear.
    insert_expired(&pg.pool, "stale-1").await;
    insert_expired(&pg.pool, "stale-2").await;
    let sweeping = PgRateLimitStore::new(pg.pool.clone(), quota(3, 60));
    let first = sweeping.check_and_consume("alice").await.unwrap();
    assert!(matches!(
        first,
        RateLimitDecision::Allowed {
            limit: 3,
            remaining: 2,
            ..
        }
    ));
    assert_eq!(row_count(&pg.pool).await, 1);

    // Later checks skip the sweep until the next interval.
    insert_expired(&pg.pool, "stale-3").await;
    for expected in [1, 0] {
        match sweeping.check_and_consume("alice").await.unwrap() {
            RateLimitDecision::Allowed {
                remaining,
                reset_after,
                ..
            } => {
                assert_eq!(remaining, expected);
                assert!(reset_after <= Duration::from_secs(60));
            }
            other => panic!("expected allowed, got {other:?}"),
        }
    }
    assert_eq!(row_count(&pg.pool).await, 2);

    match sweeping.check_and_consume("alice").await.unwrap() {
        RateLimitDecision::Limited { limit, retry_after } => {
            assert_eq!(limit, 3);
            assert!(retry_after > Duration::from_secs(18), "{retry_after:?}");
            assert!(retry_after <= Duration::from_secs(20), "{retry_after:?}");
        }
        other => panic!("expected limited, got {other:?}"),
    }

    // Other keys keep independent quotas.
    assert!(matches!(
        sweeping.check_and_consume("bob").await.unwrap(),
        RateLimitDecision::Allowed { remaining: 2, .. }
    ));

    // A second store on another pool shares the same state, as replicas would.
    // Its first check also sweeps the expired row left above.
    let replica_pool = pg.second_pool().await;
    let replica = PgRateLimitStore::new(replica_pool.clone(), quota(3, 60));
    assert!(matches!(
        replica.check_and_consume("alice").await.unwrap(),
        RateLimitDecision::Limited { .. }
    ));
    assert_eq!(row_count(&pg.pool).await, 2);
    replica_pool.close().await;

    // Once the theoretical arrival time passes, the key starts from a full quota again.
    sqlx::query(
        "UPDATE dara_rate_limit SET tat = now() - interval '1 second' WHERE bucket_key = 'alice'",
    )
    .execute(&pg.pool)
    .await
    .unwrap();
    assert!(matches!(
        sweeping.check_and_consume("alice").await.unwrap(),
        RateLimitDecision::Allowed { remaining: 2, .. }
    ));

    insert_expired(&pg.pool, "stale-4").await;
    assert_eq!(store.prune_expired().await.unwrap(), 1);
    assert_eq!(store.prune_expired().await.unwrap(), 0);
    assert_eq!(row_count(&pg.pool).await, 2);

    let closed_pool = pg.pool.clone();
    pg.cleanup().await;
    let closed = PgRateLimitStore::new(closed_pool, quota(3, 60));
    assert!(closed.ensure_schema().await.is_err());
    assert!(closed.prune_expired().await.is_err());
    assert!(closed.check_and_consume("alice").await.is_err());
}

#[tokio::test]
async fn postgres_store_admits_exactly_the_quota_under_concurrency() {
    let pg = TestPg::start().await;
    let store = Arc::new(PgRateLimitStore::new(pg.pool.clone(), quota(5, 3600)));
    store.ensure_schema().await.unwrap();

    let tasks: Vec<_> = (0..20)
        .map(|_| {
            let store = Arc::clone(&store);
            tokio::spawn(async move { store.check_and_consume("burst").await })
        })
        .collect();
    let mut allowed = 0;
    for task in tasks {
        if matches!(
            task.await.unwrap().unwrap(),
            RateLimitDecision::Allowed { .. }
        ) {
            allowed += 1;
        }
    }
    assert_eq!(allowed, 5);
    pg.cleanup().await;
}
