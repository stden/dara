#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{collections::HashMap, sync::Arc};

use axum::{
    body::Body,
    http::{header, Method, Request, StatusCode},
    middleware,
    routing::get,
    Json, Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::Utc;
use dara_oidc::{
    oidc_router, oidc_session_middleware, OidcConfig, OidcEndpoints, OidcState, OptionalUser,
};
use http_body_util::BodyExt;
use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use serde_json::{json, Value};
use tower::ServiceExt;
use url::Url;
use wiremock::{
    matchers::{method, path},
    Mock, MockServer, ResponseTemplate,
};

#[tokio::test]
async fn end_to_end_oidc_login_callback_jwks_session_and_logout() {
    let idp = MockServer::start().await;

    // Runtime-generated random signing key for the mock OIDC provider (zero static keys in Git)
    let mut jwk_secret = [0u8; 32];
    getrandom::getrandom(&mut jwk_secret).unwrap();
    let jwk_k = URL_SAFE_NO_PAD.encode(jwk_secret);

    Mock::given(method("GET"))
        .and(path("/jwks"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "keys": [{
                "kty": "oct",
                "alg": "HS256",
                "kid": "test-key-1",
                "k": jwk_k,
            }]
        })))
        .mount(&idp)
        .await;

    let endpoints = OidcEndpoints::custom(
        format!("{}/authorize", idp.uri()),
        format!("{}/token", idp.uri()),
        format!("{}/jwks", idp.uri()),
    );
    let config = OidcConfig::new(
        "acme-portal-client",
        "synthetic-client-secret",
        idp.uri(),
        "https://app.example.com/auth/callback",
        b"synthetic-32-byte-session-secret-key!!",
        endpoints,
    )
    .with_post_login_redirect("/dashboard")
    .with_allowed_id_token_algorithms(vec![Algorithm::HS256]);

    let state = Arc::new(OidcState::try_new(config).unwrap());
    let app = Router::new()
        .merge(oidc_router(state.clone()))
        .route(
            "/optional",
            get(|OptionalUser(u): OptionalUser| async move {
                Json(json!({ "authenticated": u.is_some() }))
            }),
        )
        .layer(middleware::from_fn_with_state(
            state.clone(),
            oidc_session_middleware,
        ))
        .with_state(state);

    // 1. OptionalUser returns false before login; /auth/me returns 401
    let opt_anon = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/optional")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let opt_json: Value =
        serde_json::from_slice(&opt_anon.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(opt_json["authenticated"], false);

    let me_anon = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/auth/me")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(me_anon.status(), StatusCode::UNAUTHORIZED);

    // 2. GET /auth/login sets HttpOnly state cookie and redirects to IdP with PKCE S256 + nonce
    let login_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/auth/login")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(login_res.status(), StatusCode::SEE_OTHER);
    let state_cookie = login_res
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let auth_redirect = Url::parse(
        login_res
            .headers()
            .get(header::LOCATION)
            .unwrap()
            .to_str()
            .unwrap(),
    )
    .unwrap();
    let params: HashMap<_, _> = auth_redirect.query_pairs().into_owned().collect();
    assert_eq!(params.get("code_challenge_method").unwrap(), "S256");
    let csrf_state = params.get("state").unwrap().clone();
    let nonce = params.get("nonce").unwrap().clone();

    // Sign a mock OIDC id_token matching the exact nonce, issuer, and audience
    let mut header = Header::new(Algorithm::HS256);
    header.kid = Some("test-key-1".to_string());
    let now = Utc::now().timestamp();
    let id_token = encode(
        &header,
        &json!({
            "iss": idp.uri(),
            "aud": "acme-portal-client",
            "sub": "user-alice-001",
            "email": "alice@example.com",
            "email_verified": true,
            "name": "Alice Example",
            "nonce": nonce,
            "iat": now,
            "exp": now + 3600,
        }),
        &EncodingKey::from_secret(&jwk_secret),
    )
    .unwrap();

    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "idp-access-token",
            "token_type": "Bearer",
            "id_token": id_token,
        })))
        .mount(&idp)
        .await;

    // 3. Tampered CSRF state must fail
    let bad_cb = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/auth/callback?code=synthetic-code&state=wrong-state")
                .header(header::COOKIE, &state_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_cb.status(), StatusCode::BAD_REQUEST);

    // 4. Valid /auth/callback exchanges code, verifies JWKS id_token, issues session cookie
    let cb_uri = format!(
        "/auth/callback?code=synthetic-code&state={}",
        url::form_urlencoded::byte_serialize(csrf_state.as_bytes()).collect::<String>()
    );
    let cb_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(cb_uri)
                .header(header::COOKIE, &state_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cb_res.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        cb_res.headers().get(header::LOCATION).unwrap(),
        "/dashboard"
    );

    let session_cookie = cb_res
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|s| s.starts_with("dara_oidc_session="))
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();

    // 5. Authenticated /auth/me returns Alice's profile
    let me_ok = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/auth/me")
                .header(header::COOKIE, &session_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(me_ok.status(), StatusCode::OK);
    let me_json: Value =
        serde_json::from_slice(&me_ok.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(me_json["email"], "alice@example.com");
    assert_eq!(me_json["name"], "Alice Example");

    // 6. POST /auth/logout clears session cookie
    let logout_res = app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/auth/logout")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(logout_res.status(), StatusCode::NO_CONTENT);
    let clear_hdr = logout_res
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(clear_hdr.contains("Max-Age=0"));
}

#[test]
fn google_preset_has_expected_endpoints() {
    let g = OidcEndpoints::google();
    assert_eq!(
        g.authorization_url,
        "https://accounts.google.com/o/oauth2/v2/auth"
    );
    assert_eq!(g.token_url, "https://oauth2.googleapis.com/token");
}
