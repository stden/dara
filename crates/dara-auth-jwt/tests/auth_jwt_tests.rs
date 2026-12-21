#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use axum::{
    body::Body,
    http::{header::AUTHORIZATION, HeaderMap, HeaderValue, Request, StatusCode},
    routing::get,
    Json, Router,
};
use dara_auth_jwt::{
    compute_telegram_hash, create_access_token, create_access_token_at, create_refresh_token,
    create_refresh_token_with, extract_bearer_token, now_unix_secs, telegram_data_check_string,
    validate_telegram_auth, verify_access_token, AuthError, AuthUser, JwtConfig, JwtSecret,
    OptionalAuthUser, TelegramAuthData,
};
use serde_json::{json, Value};
use tower::ServiceExt;

fn test_secret() -> JwtSecret {
    let mut buf = [0u8; 24];
    getrandom::fill(&mut buf).unwrap();
    JwtSecret::try_new(&hex::encode(buf)).unwrap()
}

#[test]
fn jwt_config_creation_verification_and_refresh_tokens() {
    assert!(matches!(
        JwtSecret::try_new(""),
        Err(AuthError::InvalidConfig(_))
    ));
    assert!(matches!(
        JwtSecret::try_new("too-short"),
        Err(AuthError::InvalidConfig(_))
    ));
    let secret = test_secret();
    assert_eq!(secret, secret.clone());
    assert!(secret.as_bytes().len() >= 16);
    assert_eq!(format!("{secret:?}"), "JwtSecret([REDACTED])");

    assert!(JwtConfig::try_new(secret.clone(), "", "aud").is_err());
    assert!(JwtConfig::try_new(secret.clone(), "iss", "  ").is_err());

    let cfg = JwtConfig::try_new(secret.clone(), "https://auth.example.test", "acme-api")
        .unwrap()
        .with_access_ttl_secs(600)
        .unwrap();
    assert!(cfg.clone().with_access_ttl_secs(0).is_err());

    assert!(create_access_token(&cfg, "   ", None, None).is_err());

    let token = create_access_token(
        &cfg,
        "user-123",
        Some("ada@example.test".to_string()),
        Some("Admin".to_string()),
    )
    .unwrap();
    let claims = verify_access_token(&cfg, &token).unwrap();
    assert_eq!(claims.sub, "user-123");
    assert_eq!(claims.email.as_deref(), Some("ada@example.test"));
    assert!(claims.has_role("admin"));
    assert!(!claims.has_role("editor"));

    let expired = create_access_token_at(&cfg, "user-123", None, None, 1000).unwrap();
    assert!(matches!(
        verify_access_token(&cfg, &expired),
        Err(AuthError::InvalidToken(_))
    ));

    let other_cfg =
        JwtConfig::try_new(test_secret(), "https://auth.example.test", "acme-api").unwrap();
    assert!(verify_access_token(&other_cfg, &token).is_err());
    assert!(verify_access_token(&cfg, "not.a.jwt").is_err());

    let now = now_unix_secs();
    assert!(now > 1_700_000_000);

    let r1 = create_refresh_token().unwrap();
    let r2 = create_refresh_token().unwrap();
    assert_eq!(r1.len(), 64);
    assert_ne!(r1, r2);
}

#[test]
fn refresh_tokens_encode_all_bytes_and_propagate_entropy_errors() {
    let generate = |available| {
        create_refresh_token_with(|bytes| {
            if available {
                bytes.fill(0x0a);
                Ok(())
            } else {
                Err("entropy unavailable")
            }
        })
    };
    assert_eq!(generate(true).unwrap(), "0a".repeat(32));
    assert_eq!(
        generate(false),
        Err(AuthError::Random("entropy unavailable".to_string()))
    );
}

#[tokio::test]
async fn axum_extractors_enforce_and_optionally_parse_bearer_tokens() {
    let mut headers = HeaderMap::new();
    assert_eq!(extract_bearer_token(&headers), None);
    headers.insert(AUTHORIZATION, HeaderValue::from_bytes(&[0xff]).unwrap());
    assert_eq!(extract_bearer_token(&headers), None);
    headers.insert(AUTHORIZATION, HeaderValue::from_static("Basic abc"));
    assert_eq!(extract_bearer_token(&headers), None);
    headers.insert(AUTHORIZATION, HeaderValue::from_static("Bearer   "));
    assert_eq!(extract_bearer_token(&headers), None);
    headers.insert(AUTHORIZATION, HeaderValue::from_static("bearer tok123"));
    assert_eq!(extract_bearer_token(&headers), Some("tok123"));

    let cfg = Arc::new(
        JwtConfig::try_new(test_secret(), "https://auth.example.test", "acme-api").unwrap(),
    );
    let token = create_access_token(&cfg, "usr-9", None, Some("member".to_string())).unwrap();

    let app = Router::new()
        .route(
            "/private",
            get(|AuthUser(claims): AuthUser| async move { Json(json!({ "sub": claims.sub })) }),
        )
        .route(
            "/public",
            get(|OptionalAuthUser(opt): OptionalAuthUser| async move {
                Json(json!({ "sub": opt.map(|c| c.sub) }))
            }),
        )
        .with_state(cfg);

    let unauth = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/private")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    let bad_tok = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/private")
                .header(AUTHORIZATION, "Bearer invalid")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_tok.status(), StatusCode::UNAUTHORIZED);

    let ok_priv = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/private")
                .header(AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok_priv.status(), StatusCode::OK);
    let body = axum::body::to_bytes(ok_priv.into_body(), 1024)
        .await
        .unwrap();
    let parsed: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(parsed["sub"], "usr-9");

    let anon_pub = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/public")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(anon_pub.status(), StatusCode::OK);
    let body = axum::body::to_bytes(anon_pub.into_body(), 1024)
        .await
        .unwrap();
    let parsed: Value = serde_json::from_slice(&body).unwrap();
    assert!(parsed["sub"].is_null());

    let auth_pub = app
        .oneshot(
            Request::builder()
                .uri("/public")
                .header(AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(auth_pub.status(), StatusCode::OK);
    let body = axum::body::to_bytes(auth_pub.into_body(), 1024)
        .await
        .unwrap();
    let parsed: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(parsed["sub"], "usr-9");
}

#[test]
fn telegram_login_widget_hmac_and_freshness_verification() {
    let bot_token = "123456:acme-test-bot-token";
    let mut data = TelegramAuthData {
        id: 42,
        first_name: "Ada".to_string(),
        last_name: Some("Lovelace".to_string()),
        username: Some("ada_dev".to_string()),
        photo_url: Some("https://cdn.example.test/ada.jpg".to_string()),
        auth_date: 1_750_000_000,
        hash: String::new(),
    };
    let check = telegram_data_check_string(&data);
    assert!(check.starts_with("auth_date=1750000000\nfirst_name=Ada\nid=42\n"));
    data.hash = compute_telegram_hash(&data, bot_token);

    assert!(validate_telegram_auth(&data, bot_token, 1_750_000_060, 300).is_ok());
    assert!(matches!(
        validate_telegram_auth(&data, "   ", 1_750_000_060, 300),
        Err(AuthError::InvalidConfig(_))
    ));
    assert!(matches!(
        validate_telegram_auth(&data, bot_token, 1_750_001_000, 300),
        Err(AuthError::InvalidTelegramAuth(_))
    ));
    assert!(matches!(
        validate_telegram_auth(&data, bot_token, 1_749_999_000, 300),
        Err(AuthError::InvalidTelegramAuth(_))
    ));

    let mut tampered = data.clone();
    tampered.first_name = "Mallory".to_string();
    assert!(matches!(
        validate_telegram_auth(&tampered, bot_token, 1_750_000_060, 300),
        Err(AuthError::InvalidTelegramAuth(_))
    ));

    let mut minimal = TelegramAuthData {
        id: 7,
        first_name: "Bob".to_string(),
        last_name: None,
        username: None,
        photo_url: None,
        auth_date: 1_750_000_000,
        hash: String::new(),
    };
    minimal.hash = compute_telegram_hash(&minimal, bot_token);
    assert!(validate_telegram_auth(&minimal, bot_token, 1_750_000_010, 300).is_ok());
}
