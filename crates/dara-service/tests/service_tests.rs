#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use axum::{
    body::Body,
    http::{header, Method, Request, StatusCode},
    middleware,
    routing::{get, post},
    Json, Router,
};
use dara_config::HttpServerConfig;
use dara_service::{
    body_limit_layer, catch_panic_layer, compression_layer, constant_time_eq_str, cors_permissive,
    cors_restricted, cors_webhook, health_router, health_router_with, init_tracing,
    init_tracing_compact, init_tracing_json, is_bot_user_agent, liveness_router, log_requests,
    probes_router, readiness_router, serve_on_port, serve_on_port_with_connect_info,
    serve_with_connect_info_and_shutdown, serve_with_shutdown, should_skip_logged_path,
    standard_layers, timeout_layer, wait_for_shutdown, ApiError, AuthRealm, BearerAuth,
    BearerSubject, BearerToken, BootstrapError, CheckCriticality, HealthResponse, HealthStatus,
    HttpBind, LivenessResponse, LivenessStatus, ProblemDetails, ReadinessRegistry,
    SimpleHealthStatus, PROBLEM_JSON,
};
use http_body_util::BodyExt;
use tokio::{net::TcpListener, sync::oneshot};
use tower::ServiceExt;

async fn read_json(res: axum::response::Response) -> serde_json::Value {
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn probes_router_and_health_models_cover_all_states() {
    assert_eq!(HealthStatus::Ok.as_str(), "ok");
    assert_eq!(HealthStatus::Degraded.as_str(), "degraded");
    assert_eq!(HealthStatus::Unhealthy.as_str(), "unhealthy");
    assert_eq!(SimpleHealthStatus::Ok.as_str(), "ok");
    assert_eq!(LivenessStatus::Alive.as_str(), "alive");
    assert!(CheckCriticality::Critical.is_critical());
    assert!(!CheckCriticality::Optional.is_critical());

    let ok = HealthResponse::ok("acme")
        .with_version("1.2.3")
        .with_uptime(42);
    assert!(ok.is_healthy());
    let degraded = HealthResponse::degraded("acme").with_message("warming cache");
    assert!(!degraded.is_healthy());
    assert_eq!(
        HealthResponse::unhealthy("acme").status,
        HealthStatus::Unhealthy
    );
    assert_eq!(LivenessResponse::default().status, LivenessStatus::Alive);

    let ready_registry = ReadinessRegistry::new("acme-catalog")
        .with_critical_check("database", || async { true })
        .with_optional_check("cache", || async { false });

    let app = liveness_router()
        .merge(readiness_router(ready_registry.clone()))
        .merge(health_router_with(|| async move { Json(degraded.clone()) }));
    let probe_res = probes_router(ready_registry.clone())
        .oneshot(Request::builder().uri("/live").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(probe_res.status(), StatusCode::OK);

    let default_health = health_router()
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(default_health.status(), StatusCode::OK);
    assert_eq!(read_json(default_health).await["status"], "ok");

    // Verify Router<S> polymorphism when merged into a stateful router.
    let stateful: Router = Router::new()
        .merge(probes_router::<std::sync::Arc<String>>(ready_registry))
        .route(
            "/state",
            get(
                |axum::extract::State(s): axum::extract::State<std::sync::Arc<String>>| async move {
                    s.as_str().to_string()
                },
            ),
        )
        .with_state(std::sync::Arc::new("acme-state".to_string()));
    let state_res = stateful
        .oneshot(
            Request::builder()
                .uri("/state")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(state_res.status(), StatusCode::OK);

    let health_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(health_res.status(), StatusCode::OK);
    assert_eq!(read_json(health_res).await["status"], "degraded");

    let live_res = app
        .clone()
        .oneshot(Request::builder().uri("/live").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(live_res.status(), StatusCode::OK);
    assert_eq!(read_json(live_res).await["status"], "alive");

    let ready_res = app
        .oneshot(
            Request::builder()
                .uri("/readyz")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ready_res.status(), StatusCode::OK);
    let json = read_json(ready_res).await;
    assert_eq!(json["ready"], true);
    assert_eq!(json["service"], "acme-catalog");
    assert_eq!(json["checks"]["database"]["healthy"], true);
    assert_eq!(json["checks"]["database"]["criticality"], "critical");
    assert_eq!(json["checks"]["cache"]["healthy"], false);
    assert_eq!(json["checks"]["cache"]["criticality"], "optional");
}

#[tokio::test]
async fn readyz_returns_503_when_critical_dependency_fails() {
    let failing =
        ReadinessRegistry::new("acme-payments").with_critical_check("database", || async { false });
    let app = probes_router(failing);

    let res = app
        .oneshot(
            Request::builder()
                .uri("/readyz")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
    let json = read_json(res).await;
    assert_eq!(json["ready"], false);
}

#[tokio::test]
async fn problem_details_all_api_error_variants_and_catch_panic() {
    let custom_problem = ProblemDetails::new(StatusCode::BAD_GATEWAY, "Upstream Failure")
        .with_type("https://acme.example.com/errors/upstream")
        .with_instance("/v1/orders/42");
    assert_eq!(custom_problem.status_code(), StatusCode::BAD_GATEWAY);
    let invalid_status = ProblemDetails::new(StatusCode::OK, "Custom").with_code("c");
    let mut bad_code_problem = invalid_status;
    bad_code_problem.status = 42;
    assert_eq!(
        bad_code_problem.status_code(),
        StatusCode::INTERNAL_SERVER_ERROR
    );

    let cases = [
        (
            ApiError::bad_request("bad"),
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            ApiError::unauthorized("unauth"),
            StatusCode::UNAUTHORIZED,
            "unauthorized",
        ),
        (
            ApiError::forbidden("forbid"),
            StatusCode::FORBIDDEN,
            "forbidden",
        ),
        (
            ApiError::not_found("missing"),
            StatusCode::NOT_FOUND,
            "not_found",
        ),
        (ApiError::conflict("dup"), StatusCode::CONFLICT, "conflict"),
        (
            ApiError::PayloadTooLarge,
            StatusCode::PAYLOAD_TOO_LARGE,
            "payload_too_large",
        ),
        (
            ApiError::validation("invalid"),
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation_error",
        ),
        (
            ApiError::TooManyRequests,
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
        ),
        (
            ApiError::unavailable("down"),
            StatusCode::SERVICE_UNAVAILABLE,
            "service_unavailable",
        ),
        (
            ApiError::Internal,
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
        ),
        (
            ApiError::Problem(custom_problem),
            StatusCode::BAD_GATEWAY,
            "bad_gateway",
        ),
    ];

    for (err, expected_status, expected_code) in cases {
        let prob = err.to_problem();
        assert_eq!(prob.status_code(), expected_status);
        if expected_status != StatusCode::BAD_GATEWAY {
            assert_eq!(prob.code.as_deref(), Some(expected_code));
        }
    }

    let app = Router::new()
        .route(
            "/missing",
            get(|| async { Err::<&str, _>(ApiError::not_found("invoice 42 was not found")) }),
        )
        .route(
            "/boom",
            get(|| async move {
                assert_eq!(1, 2, "sensitive internal connection detail");
                "unreachable"
            }),
        )
        .layer(catch_panic_layer());

    let not_found = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/missing")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(not_found.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        not_found.headers().get(header::CONTENT_TYPE).unwrap(),
        PROBLEM_JSON
    );

    let panicked = app
        .oneshot(Request::builder().uri("/boom").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(panicked.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let err_json = read_json(panicked).await;
    assert_eq!(err_json["code"], "internal_error");
    assert!(!err_json.to_string().contains("sensitive"));
}

#[tokio::test]
async fn bearer_auth_handles_all_header_and_extractor_paths() {
    assert!(constant_time_eq_str("token-alpha", "token-alpha"));
    assert!(!constant_time_eq_str("token-alpha", "token-beta"));
    assert!(BearerToken::new("alice", "   ").is_none());
    assert!(BearerAuth::single("   ").is_none());

    let single = BearerAuth::single("single-token-001").unwrap();
    assert_eq!(
        single.authenticate("single-token-001"),
        Some(BearerSubject("service".to_string()))
    );

    let tok_alice = BearerToken::new("alice", "synthetic-token-alice-001").unwrap();
    assert_eq!(tok_alice.subject(), "alice");
    assert!(tok_alice.matches("synthetic-token-alice-001"));
    assert!(!format!("{tok_alice:?}").contains("synthetic-token-alice-001"));

    assert!(AuthRealm::try_new("   ").is_none());
    assert!(AuthRealm::try_new("bad\nrealm").is_none());
    let realm = AuthRealm::try_new("acme-api").unwrap();
    assert_eq!(realm.as_str(), "acme-api");
    assert_eq!(realm.as_ref(), "acme-api");
    assert_eq!(realm.to_string(), "acme-api");

    let auth = BearerAuth::from_tokens(vec![
        tok_alice,
        BearerToken::new("bob", "synthetic-token-bob-002").unwrap(),
    ])
    .with_realm(realm);

    let unprotected_extractor = Router::new().route(
        "/direct",
        get(|BearerSubject(sub): BearerSubject| async move { sub }),
    );
    let direct_unauth = unprotected_extractor
        .oneshot(
            Request::builder()
                .uri("/direct")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(direct_unauth.status(), StatusCode::UNAUTHORIZED);

    let app = Router::new()
        .route(
            "/whoami",
            get(|BearerSubject(sub): BearerSubject| async move {
                Json(serde_json::json!({ "sub": sub }))
            }),
        )
        .layer(middleware::from_fn_with_state(auth, BearerAuth::middleware));

    for bad_req in [
        Request::builder()
            .uri("/whoami")
            .body(Body::empty())
            .unwrap(),
        Request::builder()
            .uri("/whoami")
            .header(header::AUTHORIZATION, "Basic dXNlcjpwYXNz")
            .body(Body::empty())
            .unwrap(),
        Request::builder()
            .uri("/whoami")
            .header(header::AUTHORIZATION, "Bearer    ")
            .body(Body::empty())
            .unwrap(),
        Request::builder()
            .uri("/whoami")
            .header(header::AUTHORIZATION, "Bearer a")
            .header(header::AUTHORIZATION, "Bearer b")
            .body(Body::empty())
            .unwrap(),
        Request::builder()
            .uri("/whoami")
            .header(header::AUTHORIZATION, "Bearer wrong-token")
            .body(Body::empty())
            .unwrap(),
        Request::builder()
            .uri("/whoami")
            .header(
                header::AUTHORIZATION,
                axum::http::HeaderValue::from_bytes(b"\xff").unwrap(),
            )
            .body(Body::empty())
            .unwrap(),
    ] {
        let res = app.clone().oneshot(bad_req).await.unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    }

    let ok = app
        .oneshot(
            Request::builder()
                .uri("/whoami")
                .header(header::AUTHORIZATION, "Bearer synthetic-token-bob-002")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok.status(), StatusCode::OK);
    assert_eq!(read_json(ok).await["sub"], "bob");
}

#[tokio::test]
async fn middleware_logging_and_bootstrap_runners_work() {
    // Exercise log_requests, panic_response, wait_for_shutdown, and serve_* with NoSubscriber + tracing::log bridge
    struct NoopLog;
    impl tracing::log::Log for NoopLog {
        fn enabled(&self, _metadata: &tracing::log::Metadata<'_>) -> bool {
            true
        }
        fn log(&self, _record: &tracing::log::Record<'_>) {}
        fn flush(&self) {}
    }
    static NOOP_LOG: NoopLog = NoopLog;

    let _ = tracing::log::set_logger(&NOOP_LOG);
    tracing::log::set_max_level(tracing::log::LevelFilter::Trace);
    let pre_trace_app = Router::new()
        .route("/ok", get(|| async { StatusCode::OK }))
        .route("/fail", get(|| async { StatusCode::INTERNAL_SERVER_ERROR }))
        .layer(middleware::from_fn(log_requests));
    let no_sub = tracing::subscriber::set_default(tracing::subscriber::NoSubscriber::default());
    let _ = dara_service::panic_response(Box::new("silent panic"));
    assert_eq!(
        pre_trace_app
            .clone()
            .oneshot(Request::builder().uri("/ok").body(Body::empty()).unwrap())
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        pre_trace_app
            .oneshot(Request::builder().uri("/fail").body(Body::empty()).unwrap())
            .await
            .unwrap()
            .status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    wait_for_shutdown(std::future::ready(()), std::future::pending()).await;
    wait_for_shutdown(std::future::pending(), std::future::ready(())).await;
    let bind_log_a = HttpBind::new("127.0.0.1", 0);
    let (tx_la, rx_la) = oneshot::channel::<()>();
    let srv_la = tokio::spawn(async move {
        serve_with_shutdown(
            Router::new().route("/ok", get(|| async { "ok" })),
            &bind_log_a,
            async move {
                let _ = rx_la.await;
            },
        )
        .await
    });
    tokio::task::yield_now().await;
    let _ = tx_la.send(());
    assert!(srv_la.await.unwrap().is_ok());

    let bind_log_b = HttpBind::new("127.0.0.1", 0);
    let (tx_lb, rx_lb) = oneshot::channel::<()>();
    let srv_lb = tokio::spawn(async move {
        serve_with_connect_info_and_shutdown(
            Router::new().route("/ok", get(|| async { "ok" })),
            &bind_log_b,
            async move {
                let _ = rx_lb.await;
            },
        )
        .await
    });
    tokio::task::yield_now().await;
    let _ = tx_lb.send(());
    assert!(srv_lb.await.unwrap().is_ok());
    drop(no_sub);
    tracing::log::set_max_level(tracing::log::LevelFilter::Off);

    init_tracing();
    init_tracing_compact();
    init_tracing_json();
    let _ = dara_service::panic_response(Box::new("logged panic"));

    assert!(is_bot_user_agent("Mozilla/5.0 (compatible; Googlebot/2.1)"));
    assert!(!is_bot_user_agent("Mozilla/5.0 Safari/605.1"));
    assert!(should_skip_logged_path("/readyz"));
    assert!(should_skip_logged_path("/assets/app.js"));
    assert!(!should_skip_logged_path("/v1/widgets"));

    let app = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/echo", post(|body: String| async move { body }))
        .route("/err", get(|| async { StatusCode::INTERNAL_SERVER_ERROR }))
        .layer(body_limit_layer(16))
        .layer(compression_layer())
        .layer(standard_layers(Duration::from_secs(2)))
        .layer(cors_restricted(vec!["https://app.example.com".to_string()]))
        .layer(middleware::from_fn(log_requests));

    let skipped = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(skipped.status(), StatusCode::OK);

    let echo_ok = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/echo")
                .body(Body::from("hi"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(echo_ok.status(), StatusCode::OK);

    let err_500 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/err")
                .header(header::USER_AGENT, "curl/8.0")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(err_500.status(), StatusCode::INTERNAL_SERVER_ERROR);

    let permissive_app = Router::new()
        .route("/", get(|| async { "ok" }))
        .layer(cors_permissive())
        .layer(cors_webhook());
    let perm_res = permissive_app
        .oneshot(
            Request::builder()
                .uri("/")
                .header(header::ORIGIN, "https://other.example.com")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(perm_res.status(), StatusCode::OK);

    let oversized = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/echo")
                .body(Body::from("this payload exceeds sixteen bytes"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(oversized.status(), StatusCode::PAYLOAD_TOO_LARGE);

    let preflight = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::OPTIONS)
                .uri("/echo")
                .header(header::ORIGIN, "https://app.example.com")
                .header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        preflight
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .and_then(|v| v.to_str().ok()),
        Some("https://app.example.com")
    );

    // HttpBind conversions & IPv6 formatting
    assert_eq!(HttpBind::default().address(), "0.0.0.0:3000");
    assert_eq!(HttpBind::new("::1", 8080).address(), "[::1]:8080");
    let cfg = HttpServerConfig::try_new("127.0.0.1", 3000).unwrap();
    assert_eq!(HttpBind::from(&cfg).address(), "127.0.0.1:3000");
    assert_eq!(HttpBind::from(cfg).address(), "127.0.0.1:3000");

    // wait_for_shutdown SIGINT and SIGTERM branches
    wait_for_shutdown(std::future::ready(()), std::future::pending()).await;
    wait_for_shutdown(std::future::pending(), std::future::ready(())).await;

    // serve_with_shutdown and serve_with_connect_info_and_shutdown
    let bind_a = HttpBind::new("127.0.0.1", 0);
    let (tx1, rx1) = oneshot::channel::<()>();
    let srv1 = tokio::spawn(async move {
        serve_with_shutdown(app.clone(), &bind_a, async move {
            let _ = rx1.await;
        })
        .await
    });
    tokio::task::yield_now().await;
    let _ = tx1.send(());
    assert!(srv1.await.unwrap().is_ok());

    let bind_b = HttpBind::new("127.0.0.1", 0);
    let (tx2, rx2) = oneshot::channel::<()>();
    let app2 = Router::new().route("/ok", get(|| async { "ok" }));
    let srv2 = tokio::spawn(async move {
        serve_with_connect_info_and_shutdown(app2, &bind_b, async move {
            let _ = rx2.await;
        })
        .await
    });
    tokio::task::yield_now().await;
    let _ = tx2.send(());
    assert!(srv2.await.unwrap().is_ok());

    // Occupied port -> BootstrapError::Bind for serve_on_port and serve_on_port_with_connect_info
    let occupied = TcpListener::bind("0.0.0.0:0").await.unwrap();
    let occupied_port = occupied.local_addr().unwrap().port();
    let err1 = serve_on_port(Router::new(), occupied_port)
        .await
        .unwrap_err();
    assert!(matches!(err1, BootstrapError::Bind { .. }));
    let err2 = serve_on_port_with_connect_info(Router::new(), occupied_port)
        .await
        .unwrap_err();
    assert!(matches!(err2, BootstrapError::Bind { .. }));
}

#[tokio::test(start_paused = true)]
async fn timeout_layer_returns_408_with_paused_clock() {
    let app = Router::new()
        .route(
            "/slow",
            get(|| async { std::future::pending::<&'static str>().await }),
        )
        .layer(timeout_layer(Duration::from_millis(40)))
        .layer(middleware::from_fn(log_requests));

    let res = app
        .oneshot(Request::builder().uri("/slow").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::REQUEST_TIMEOUT);
}
