#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{sync::Arc, time::Duration};

use dara_rate_limit::{
    KeyedRateLimiter, RateLimitConfig, RateLimitDecision, RateLimitError, RateLimitStore,
};

#[tokio::test]
async fn in_memory_store_checks_and_consumes_per_key() {
    let config = RateLimitConfig::try_new(2, Duration::from_secs(60)).unwrap();
    let store: Arc<dyn RateLimitStore> = Arc::new(KeyedRateLimiter::new(config));

    assert!(matches!(
        store.check_and_consume("login:alice").await.unwrap(),
        RateLimitDecision::Allowed { remaining: 1, .. }
    ));
    assert!(matches!(
        store.check_and_consume("login:alice").await.unwrap(),
        RateLimitDecision::Allowed { remaining: 0, .. }
    ));
    assert!(matches!(
        store.check_and_consume("login:alice").await.unwrap(),
        RateLimitDecision::Limited { limit: 2, .. }
    ));
    assert!(matches!(
        store.check_and_consume("login:bob").await.unwrap(),
        RateLimitDecision::Allowed { remaining: 1, .. }
    ));
}

#[test]
fn backend_errors_render_their_cause() {
    let err = RateLimitError::Backend("connection refused".to_string());
    assert_eq!(
        err.to_string(),
        "rate-limit store backend failed: connection refused"
    );
}
