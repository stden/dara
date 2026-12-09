#![allow(clippy::unwrap_used, clippy::expect_used)]

use axum::{
    body::Body,
    http::{header, Method, Request, StatusCode},
    middleware,
    routing::{get, post},
    Json, Router,
};
use dara_config::HttpServerConfig;
use dara_service::{
    body_limit_layer, catch_panic_layer, constant_time_eq_str, cors_restricted, init_tracing,
    is_bot_user_agent, log_requests, probes_router, serve_with_shutdown, should_skip_logged_path,
    ApiError, BearerAuth, BearerSubject, BearerToken, HttpBind, ProblemDetails, ReadinessRegistry,
    PROBLEM_JSON,
};
use http_body_util::BodyExt;
use tokio::sync::oneshot;
use tower::ServiceExt;

async fn read_json(res: axum::response::Response) -> serde_json::Value {
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn probes_router_reports_health_liveness_and_readiness() {
    let ready_registry = ReadinessRegistry::new("acme-catalog")
        .with_critical_check("database", || async { true })
        .with_optional_check("cache", || async { false });

    let app = probes_router(ready_registry);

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
    assert_eq!(read_json(health_res).await["status"], "ok");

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
    assert_eq!(json["checks"]["cache"]["healthy"], false);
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
async fn problem_details_and_catch_panic_sanitize_errors() {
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
    let body: ProblemDetails = serde_json::from_value(read_json(not_found).await).unwrap();
    assert_eq!(body.status, 404);
    assert_eq!(body.code.as_deref(), Some("not_found"));
    assert_eq!(body.detail.as_deref(), Some("invoice 42 was not found"));

    let panicked = app
        .oneshot(Request::builder().uri("/boom").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(panicked.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        panicked.headers().get(header::CONTENT_TYPE).unwrap(),
        PROBLEM_JSON
    );
    let err_json = read_json(panicked).await;
    assert_eq!(err_json["code"], "internal_error");
    assert!(!err_json.to_string().contains("sensitive"));
}

#[tokio::test]
async fn bearer_auth_verifies_tokens_in_constant_time() {
    assert!(constant_time_eq_str("token-alpha", "token-alpha"));
    assert!(!constant_time_eq_str("token-alpha", "token-beta"));

    let auth = BearerAuth::from_tokens(vec![
        BearerToken::new("alice", "synthetic-token-alice-001").unwrap(),
        BearerToken::new("bob", "synthetic-token-bob-002").unwrap(),
    ])
    .with_realm("acme-api");

    let app = Router::new()
        .route(
            "/whoami",
            get(|BearerSubject(sub): BearerSubject| async move {
                Json(serde_json::json!({ "sub": sub }))
            }),
        )
        .layer(middleware::from_fn_with_state(auth, BearerAuth::middleware));

    let unauth = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/whoami")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        unauth.headers().get(header::WWW_AUTHENTICATE).unwrap(),
        "Bearer realm=\"acme-api\""
    );

    let wrong = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/whoami")
                .header(header::AUTHORIZATION, "Bearer wrong-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);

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
async fn body_limit_cors_logging_and_graceful_shutdown_work() {
    init_tracing();
    init_tracing();

    assert!(is_bot_user_agent("Mozilla/5.0 (compatible; Googlebot/2.1)"));
    assert!(!is_bot_user_agent("Mozilla/5.0 Safari/605.1"));
    assert!(should_skip_logged_path("/readyz"));
    assert!(should_skip_logged_path("/assets/app.js"));
    assert!(!should_skip_logged_path("/v1/widgets"));

    let app = Router::new()
        .route("/echo", post(|body: String| async move { body }))
        .layer(body_limit_layer(16))
        .layer(cors_restricted(vec!["https://app.example.com".to_string()]))
        .layer(middleware::from_fn(log_requests));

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

    let cfg = HttpServerConfig::try_new("127.0.0.1", 3000).unwrap();
    let bind = HttpBind::new(cfg.host, 0);
    let (tx, rx) = oneshot::channel::<()>();
    let server = tokio::spawn(async move {
        serve_with_shutdown(app, &bind, async move {
            let _ = rx.await;
        })
        .await
    });
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    let _ = tx.send(());
    assert!(server.await.unwrap().is_ok());
}
