#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::Arc,
    time::{Duration, Instant},
};

use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{header, HeaderMap, HeaderValue, Request, StatusCode},
    middleware,
    routing::get,
    Router,
};
use dara_rate_limit::{
    extract_client_ip, normalize_ip, rate_limit_middleware, ClientIp, IpRateLimiter,
    KeyedRateLimiter, MissingIpPolicy, ProxyTrust, RateLimitConfig, RateLimitDecision,
    RateLimitError, RateLimitState,
};
use http_body_util::BodyExt;
use tower::ServiceExt;

#[test]
fn client_ip_normalization_bucket_keys_and_proxy_trust_work() {
    let v4 = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 7));
    let mapped = IpAddr::V6(Ipv4Addr::new(198, 51, 100, 7).to_ipv6_mapped());
    assert_eq!(normalize_ip(v4), v4);
    assert_eq!(normalize_ip(mapped), v4);

    let v6 = IpAddr::V6("2001:db8:1234:5678::42".parse::<Ipv6Addr>().unwrap());
    let cip_v6 = ClientIp::from(v6);
    assert_eq!(cip_v6.as_ip(), v6);
    assert_eq!(cip_v6.to_string(), "2001:db8:1234:5678::42");
    assert_eq!(cip_v6.bucket_key(true), "2001:0db8:1234:5678::/64");
    assert_eq!(cip_v6.bucket_key(false), "2001:db8:1234:5678::42");
    assert_eq!(ClientIp::new(mapped).bucket_key(true), "198.51.100.7");

    let loopback: SocketAddr = "127.0.0.1:41234".parse().unwrap();
    let private_10: SocketAddr = "10.0.1.5:41234".parse().unwrap();
    let private_172: SocketAddr = "172.16.0.5:41234".parse().unwrap();
    let private_192: SocketAddr = "192.168.1.5:41234".parse().unwrap();
    let private_v6: SocketAddr = "[fd00::1]:41234".parse().unwrap();
    let public_peer: SocketAddr = "203.0.113.9:41234".parse().unwrap();

    assert!(!ProxyTrust::None.is_trusted_peer(loopback.ip()));
    assert!(ProxyTrust::LoopbackOnly.is_trusted_peer(loopback.ip()));
    assert!(!ProxyTrust::LoopbackOnly.is_trusted_peer(public_peer.ip()));
    assert!(ProxyTrust::PrivateAndLoopback.is_trusted_peer(private_10.ip()));
    assert!(ProxyTrust::PrivateAndLoopback.is_trusted_peer(private_172.ip()));
    assert!(ProxyTrust::PrivateAndLoopback.is_trusted_peer(private_192.ip()));
    assert!(ProxyTrust::PrivateAndLoopback.is_trusted_peer(private_v6.ip()));
    assert!(!ProxyTrust::PrivateAndLoopback.is_trusted_peer(public_peer.ip()));
    let explicit = ProxyTrust::Explicit(vec![public_peer.ip()]);
    assert!(explicit.is_trusted_peer(public_peer.ip()));
    assert!(!explicit.is_trusted_peer(loopback.ip()));
    assert!(ProxyTrust::ForwardedHeadersOnly.is_trusted_peer(public_peer.ip()));

    let mut xff_headers = HeaderMap::new();
    xff_headers.insert(
        "x-forwarded-for",
        HeaderValue::from_static("198.51.100.1, 198.51.100.2"),
    );
    assert_eq!(
        extract_client_ip(Some(loopback), &xff_headers, &ProxyTrust::LoopbackOnly).unwrap(),
        ClientIp::new("198.51.100.2".parse().unwrap())
    );
    assert_eq!(
        extract_client_ip(Some(public_peer), &xff_headers, &ProxyTrust::LoopbackOnly).unwrap(),
        ClientIp::new(public_peer.ip())
    );
    assert_eq!(
        extract_client_ip(Some(loopback), &HeaderMap::new(), &ProxyTrust::LoopbackOnly).unwrap(),
        ClientIp::new(loopback.ip())
    );

    let mut real_ip_headers = HeaderMap::new();
    real_ip_headers.insert("x-real-ip", HeaderValue::from_static("198.51.100.88"));
    assert_eq!(
        extract_client_ip(None, &real_ip_headers, &ProxyTrust::ForwardedHeadersOnly).unwrap(),
        ClientIp::new("198.51.100.88".parse().unwrap())
    );
    assert!(extract_client_ip(None, &real_ip_headers, &ProxyTrust::LoopbackOnly).is_none());
}

#[test]
fn gcra_keyed_limiter_enforces_quota_evicts_expired_and_caps_memory() {
    assert!(RateLimitConfig::try_new(0, Duration::from_secs(60)).is_err());
    assert!(RateLimitConfig::try_new(5, Duration::ZERO).is_err());
    let base_err = RateLimitError::InvalidConfig("bad".to_string());
    assert!(!base_err.to_string().is_empty() && !format!("{base_err:?}").is_empty());

    let cfg = RateLimitConfig::try_new(3, Duration::from_secs(60))
        .unwrap()
        .with_max_tracked_keys(2)
        .unwrap()
        .with_ipv6_prefix_grouping(false);
    assert!(RateLimitConfig::try_new(3, Duration::from_secs(60))
        .unwrap()
        .with_max_tracked_keys(0)
        .is_err());

    let limiter = KeyedRateLimiter::new(cfg);
    assert_eq!(limiter.config().max_requests.get(), 3);
    let t0 = Instant::now();

    assert!(matches!(
        limiter.check_at("alice", t0),
        RateLimitDecision::Allowed { remaining: 2, .. }
    ));
    assert!(matches!(
        limiter.check_at("alice", t0),
        RateLimitDecision::Allowed { remaining: 1, .. }
    ));
    assert!(matches!(
        limiter.check_at("alice", t0),
        RateLimitDecision::Allowed { remaining: 0, .. }
    ));
    assert!(matches!(
        limiter.check_at("alice", t0),
        RateLimitDecision::Limited { .. }
    ));

    // Advance by one full slot (20s) -> 1 request replenishes
    assert!(matches!(
        limiter.check_at("alice", t0 + Duration::from_secs(20)),
        RateLimitDecision::Allowed { .. }
    ));

    // Fill max_tracked_keys = 2 with "bob", then a 3rd key fails closed before expiry
    assert!(matches!(
        limiter.check_at("bob", t0),
        RateLimitDecision::Allowed { .. }
    ));
    assert_eq!(limiter.tracked_keys(), 2);
    assert!(matches!(
        limiter.check_at("charlie", t0),
        RateLimitDecision::Limited { .. }
    ));

    // After all TAT entries expire (t0 + 120s), "charlie" evicts expired keys and succeeds
    assert!(matches!(
        limiter.check_at("charlie", t0 + Duration::from_secs(120)),
        RateLimitDecision::Allowed { .. }
    ));

    // Heap compaction when expiry.len() > cap * 2 (cap = 2 -> > 4 pushes for same key)
    let compact_limiter = KeyedRateLimiter::new(
        RateLimitConfig::try_new(10, Duration::from_secs(10))
            .unwrap()
            .with_max_tracked_keys(2)
            .unwrap(),
    );
    for i in 0..8 {
        let _ = compact_limiter.check_at("steady", t0 + Duration::from_millis(i * 100));
    }
    assert_eq!(compact_limiter.tracked_keys(), 1);
    assert!(matches!(
        compact_limiter.check("live-key"),
        RateLimitDecision::Allowed { .. }
    ));

    // Stale heap entry check when a key is updated so an older TAT sits at heap top
    let stale_limiter = KeyedRateLimiter::new(
        RateLimitConfig::try_new(5, Duration::from_secs(10))
            .unwrap()
            .with_max_tracked_keys(1)
            .unwrap(),
    );
    let _ = stale_limiter.check_at("k1", t0);
    let _ = stale_limiter.check_at("k1", t0 + Duration::from_secs(5));
    // k1 first TAT (t0 + 2s) is popped at t0 + 3s while k1's actual TAT is t0 + 7s (> now), so k2 still fails closed
    assert!(matches!(
        stale_limiter.check_at("k2", t0 + Duration::from_secs(3)),
        RateLimitDecision::Limited { .. }
    ));

    let ip_lim = IpRateLimiter::new(cfg);
    assert_eq!(ip_lim.config().max_requests.get(), 3);
    assert!(matches!(
        ip_lim.check_ip(ClientIp::new("198.51.100.9".parse().unwrap())),
        RateLimitDecision::Allowed { .. }
    ));
}

#[tokio::test]
async fn axum_middleware_sets_rate_limit_headers_and_429_problem_details() {
    struct NoopLog;
    impl tracing::log::Log for NoopLog {
        fn enabled(&self, _metadata: &tracing::log::Metadata<'_>) -> bool {
            true
        }
        fn log(&self, record: &tracing::log::Record<'_>) {
            let _ = record.args().to_string();
        }
        fn flush(&self) {}
    }
    static NOOP_LOG: NoopLog = NoopLog;
    let _ = tracing::log::set_logger(&NOOP_LOG);
    tracing::log::set_max_level(tracing::log::LevelFilter::Trace);

    let cfg = RateLimitConfig::try_new(2, Duration::from_secs(10)).unwrap();
    let limiter = Arc::new(IpRateLimiter::new(cfg));
    let state = RateLimitState::new(limiter, ProxyTrust::ForwardedHeadersOnly);

    let app = Router::new()
        .route("/submit", get(|| async { "accepted" }))
        .layer(middleware::from_fn_with_state(state, rate_limit_middleware));

    for expected_rem in ["1", "0"] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/submit")
                    .header("x-real-ip", "198.51.100.50")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(
            res.headers()
                .get("x-ratelimit-remaining")
                .and_then(|v| v.to_str().ok()),
            Some(expected_rem)
        );
    }

    let blocked = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/submit")
                .header("x-real-ip", "198.51.100.50")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(blocked.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        blocked
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("application/problem+json")
    );
    assert!(blocked.headers().get(header::RETRY_AFTER).is_some());
    let body_bytes = blocked.into_body().collect().await.unwrap().to_bytes();
    let body_json: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();
    assert_eq!(body_json["status"], 429);

    // Sub-second whole-second ceiling branch
    let exact_sec_cfg = RateLimitConfig::try_new(1, Duration::from_secs(2)).unwrap();
    let exact_app =
        Router::new()
            .route("/ping", get(|| async { "ok" }))
            .layer(middleware::from_fn_with_state(
                RateLimitState::new(
                    Arc::new(IpRateLimiter::new(exact_sec_cfg)),
                    ProxyTrust::None,
                ),
                rate_limit_middleware,
            ));
    let mut exact_req = Request::builder().uri("/ping").body(Body::empty()).unwrap();
    exact_req.extensions_mut().insert(ConnectInfo::<SocketAddr>(
        "198.51.100.77:5555".parse().unwrap(),
    ));
    let r1 = exact_app.oneshot(exact_req).await.unwrap();
    assert_eq!(r1.status(), StatusCode::OK);
    assert_eq!(
        r1.headers()
            .get("x-ratelimit-reset")
            .and_then(|v| v.to_str().ok()),
        Some("2")
    );

    // MissingIpPolicy::Allow and MissingIpPolicy::Reject
    let lim_allow = Arc::new(IpRateLimiter::new(cfg));
    let allow_app =
        Router::new()
            .route("/x", get(|| async { "ok" }))
            .layer(middleware::from_fn_with_state(
                RateLimitState::new(lim_allow.clone(), ProxyTrust::None)
                    .with_missing_ip_policy(MissingIpPolicy::Allow),
                rate_limit_middleware,
            ));
    assert_eq!(
        allow_app
            .oneshot(Request::builder().uri("/x").body(Body::empty()).unwrap())
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );

    let reject_app =
        Router::new()
            .route("/x", get(|| async { "ok" }))
            .layer(middleware::from_fn_with_state(
                RateLimitState::new(lim_allow, ProxyTrust::None)
                    .with_missing_ip_policy(MissingIpPolicy::Reject),
                rate_limit_middleware,
            ));
    assert_eq!(
        reject_app
            .oneshot(Request::builder().uri("/x").body(Body::empty()).unwrap())
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );

    // Default MissingIpPolicy::SharedBucket limits requests without peer or trusted headers
    let shared_app =
        Router::new()
            .route("/x", get(|| async { "ok" }))
            .layer(middleware::from_fn_with_state(
                RateLimitState::new(
                    Arc::new(IpRateLimiter::new(
                        RateLimitConfig::try_new(1, Duration::from_secs(10)).unwrap(),
                    )),
                    ProxyTrust::None,
                ),
                rate_limit_middleware,
            ));
    assert_eq!(
        shared_app
            .clone()
            .oneshot(Request::builder().uri("/x").body(Body::empty()).unwrap())
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    struct VisitAll;
    impl tracing::field::Visit for VisitAll {
        fn record_debug(&mut self, _field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            let _ = format!("{value:?}");
        }
    }
    struct TraceAll;
    impl tracing::Subscriber for TraceAll {
        fn register_callsite(
            &self,
            _metadata: &'static tracing::Metadata<'static>,
        ) -> tracing::subscriber::Interest {
            tracing::subscriber::Interest::sometimes()
        }
        fn max_level_hint(&self) -> Option<tracing::level_filters::LevelFilter> {
            Some(tracing::level_filters::LevelFilter::TRACE)
        }
        fn enabled(&self, _metadata: &tracing::Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _span: &tracing::span::Id, values: &tracing::span::Record<'_>) {
            values.record(&mut VisitAll);
        }
        fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            event.record(&mut VisitAll);
        }
        fn enter(&self, _span: &tracing::span::Id) {}
        fn exit(&self, _span: &tracing::span::Id) {}
    }
    let _ = tracing::subscriber::set_global_default(TraceAll);

    assert_eq!(
        shared_app
            .oneshot(Request::builder().uri("/x").body(Body::empty()).unwrap())
            .await
            .unwrap()
            .status(),
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[tokio::test]
async fn gcra_limiter_enforces_exact_quota_and_memory_cap_under_concurrent_tasks() {
    let cfg = RateLimitConfig::try_new(10, Duration::from_secs(60))
        .unwrap()
        .with_max_tracked_keys(16)
        .unwrap();
    let limiter = Arc::new(KeyedRateLimiter::new(cfg));
    let now = Instant::now();

    let mut handles = Vec::new();
    for _ in 0..32 {
        let lim = limiter.clone();
        handles.push(tokio::spawn(async move {
            matches!(
                lim.check_at("shared-hot-key", now),
                RateLimitDecision::Allowed { .. }
            )
        }));
    }

    let mut allowed = 0usize;
    for handle in handles {
        if handle.await.unwrap() {
            allowed += 1;
        }
    }
    assert_eq!(allowed, 10);

    for idx in 0..40 {
        let _ = limiter.check_at(&format!("distinct-key-{idx}"), now);
    }
    assert!(limiter.tracked_keys() <= 16);
}
