#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    collections::HashMap,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    body::Body,
    http::{header, HeaderMap, Method, Request, StatusCode},
    middleware,
    response::IntoResponse,
    routing::get,
    Json, Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use dara_oidc::{
    cookies::{build_cookie_header, random_token, random_token_with, read_cookie, SessionManager},
    jwks::JwksVerifier,
    oidc_router, oidc_session_middleware, ClientSecret, CookieSameSite, OidcClientId, OidcConfig,
    OidcEndpoints, OidcError, OidcState, OidcUser, OptionalUser, SessionSecret, SubjectId,
    TokenKind,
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

fn unix_now() -> i64 {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    i64::try_from(secs).unwrap_or(i64::MAX)
}

#[tokio::test]
async fn end_to_end_oidc_login_callback_jwks_session_and_logout() {
    let idp = MockServer::start().await;

    // Runtime-generated random signing key for the mock OIDC provider (zero static keys in Git)
    let mut jwk_secret = [0u8; 32];
    getrandom::fill(&mut jwk_secret).unwrap();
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
    assert!(format!("{config:?}").contains("acme-portal-client"));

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
        .with_state(state.clone());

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

    let mut header = Header::new(Algorithm::HS256);
    header.kid = Some("test-key-1".to_string());
    let now = unix_now();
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
        &EncodingKey::from_secret(&jwk_secret).unwrap(),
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
                .uri(cb_uri.clone())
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

    // Second callback hits JWKS cache directly (cached branch)
    let cb_cached = app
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
    assert_eq!(cb_cached.status(), StatusCode::SEE_OTHER);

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
    let session_jwt = session_cookie.split_once('=').unwrap().1;

    // 5. Authenticated /auth/me via cookie AND via Bearer authorization header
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

    let me_bearer = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/auth/me")
                .header(header::AUTHORIZATION, format!("Bearer {session_jwt}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(me_bearer.status(), StatusCode::OK);

    // Invalid Bearer falls back to unauthenticated (401)
    let me_bad_bearer = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/auth/me")
                .header(header::AUTHORIZATION, "Bearer bad.jwt.token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(me_bad_bearer.status(), StatusCode::UNAUTHORIZED);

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

#[tokio::test]
async fn oidc_error_paths_rng_failure_cookies_and_jwks_edges() {
    assert_eq!(
        OidcEndpoints::default().authorization_url,
        "https://accounts.google.com/o/oauth2/v2/auth"
    );

    // RNG success and propagated failure (no zeroed buffer fallback!)
    assert!(random_token().is_ok());
    let rng_err = random_token_with(|_| Err("entropy unavailable")).unwrap_err();
    assert!(matches!(rng_err, OidcError::Rng(_)));
    assert_eq!(
        rng_err.into_response().status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );

    // All OidcError status mappings
    assert_eq!(
        OidcError::WeakSessionSecret.into_response().status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert_eq!(
        OidcError::InvalidUrl("bad".into()).into_response().status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert_eq!(
        OidcError::Http("down".into()).into_response().status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert_eq!(
        OidcError::Unauthorized.into_response().status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        OidcError::InvalidCallback("bad").into_response().status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        OidcError::InvalidIdToken("bad").into_response().status(),
        StatusCode::UNAUTHORIZED
    );

    // Weak secret rejected; cross-kind JWT rejected; duplicate cookie rejected
    assert!(SessionManager::try_new(b"").is_err());
    assert!(SessionManager::try_new(b"too-short").is_err());
    let valid_secret = SessionSecret::try_new(b"synthetic-32-byte-session-secret-key!!").unwrap();
    assert_eq!(
        valid_secret.as_bytes(),
        b"synthetic-32-byte-session-secret-key!!"
    );
    assert_eq!(valid_secret, valid_secret.clone());
    assert!(format!("{valid_secret:?}").contains("[REDACTED]"));
    let cs = ClientSecret::from("secret".to_string());
    assert_eq!(cs.as_str(), "secret");
    assert_eq!(ClientSecret::from("secret").as_str(), "secret");
    assert!(format!("{cs:?}").contains("[REDACTED]"));
    let cid = OidcClientId::from("cid".to_string());
    assert_eq!(cid.as_str(), "cid");
    assert_eq!(cid.as_ref(), "cid");
    assert_eq!(cid.to_string(), "cid");
    let sub_id = SubjectId::from("u1".to_string());
    assert_eq!(sub_id.as_str(), "u1");
    assert_eq!(sub_id.as_ref(), "u1");
    assert_eq!(sub_id.to_string(), "u1");
    assert_eq!(SubjectId::from("u1").as_str(), "u1");
    assert_eq!(CookieSameSite::default().as_str(), "Lax");
    assert_eq!(CookieSameSite::Strict.as_str(), "Strict");
    assert_eq!(CookieSameSite::None.as_str(), "None");

    let mgr = SessionManager::try_new(b"synthetic-32-byte-session-secret-key!!").unwrap();
    let user = OidcUser {
        sub: sub_id,
        email: "alice@example.com".into(),
        email_verified: true,
        name: None,
        picture: None,
    };
    let sess = mgr.issue_session(&user, 60).unwrap();
    assert!(mgr.verify_session("not.a.jwt").is_err());
    // Pass a TokenKind::OidcAttempt token shaped like SessionClaims so kind != OidcSession runs!
    let wrong_kind_session = encode(
        &Header::new(Algorithm::HS256),
        &json!({
            "kind": TokenKind::OidcAttempt,
            "user": user,
            "iat": 1,
            "exp": unix_now() + 60
        }),
        &EncodingKey::from_secret(b"synthetic-32-byte-session-secret-key!!").unwrap(),
    )
    .unwrap();
    assert!(mgr.verify_session(&wrong_kind_session).is_err());

    let mut dup_headers = HeaderMap::new();
    dup_headers.append(
        header::COOKIE,
        "dara_oidc_session=a; dara_oidc_session=b".parse().unwrap(),
    );
    assert!(read_cookie(&dup_headers, "dara_oidc_session").is_none());

    // verify_attempt wrong kind (TokenKind::OidcSession passed as attempt cookie)
    let wrong_kind_attempt = encode(
        &Header::new(Algorithm::HS256),
        &json!({
            "kind": TokenKind::OidcSession,
            "state": "s",
            "nonce": "n",
            "pkce_verifier": "v",
            "iat": 1,
            "exp": unix_now() + 60
        }),
        &EncodingKey::from_secret(b"synthetic-32-byte-session-secret-key!!").unwrap(),
    )
    .unwrap();
    let _ = sess;

    // HTTP mock tests for JWKS and route errors
    let idp = MockServer::start().await;
    let mut jwk_secret = [0u8; 32];
    getrandom::fill(&mut jwk_secret).unwrap();
    let jwk_k = URL_SAFE_NO_PAD.encode(jwk_secret);

    Mock::given(method("GET"))
        .and(path("/jwks"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "keys": [{ "kty": "oct", "alg": "HS256", "kid": "k1", "k": jwk_k }]
        })))
        .mount(&idp)
        .await;
    Mock::given(method("GET"))
        .and(path("/jwks-500"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&idp)
        .await;

    let http = reqwest::Client::new();
    let verifier = JwksVerifier::new(http.clone());
    let mut cfg = OidcConfig::new(
        "acme-client",
        "secret",
        idp.uri(),
        "http://127.0.0.1:8080/auth/callback",
        b"synthetic-32-byte-session-secret-key!!",
        OidcEndpoints::custom(
            "not a valid url",
            format!("{}/token", idp.uri()),
            format!("{}/jwks", idp.uri()),
        ),
    )
    .with_allowed_id_token_algorithms(vec![Algorithm::HS256]);

    // Bad header & disallowed algorithm
    assert!(verifier
        .verify_id_token(&cfg, "not-a-jwt", "n1")
        .await
        .is_err());
    let hs512_hdr = Header::new(Algorithm::HS512);
    let hs512_tok = encode(
        &hs512_hdr,
        &json!({"sub": "1"}),
        &EncodingKey::from_secret(&jwk_secret).unwrap(),
    )
    .unwrap();
    assert!(verifier
        .verify_id_token(&cfg, &hs512_tok, "n1")
        .await
        .is_err());

    // Unknown kid during refresh -> missing key -> then cooldown rejection
    let mut unknown_kid_hdr = Header::new(Algorithm::HS256);
    unknown_kid_hdr.kid = Some("missing-kid".to_string());
    let unknown_kid_tok = encode(
        &unknown_kid_hdr,
        &json!({"sub": "1"}),
        &EncodingKey::from_secret(&jwk_secret).unwrap(),
    )
    .unwrap();
    assert!(verifier
        .verify_id_token(&cfg, &unknown_kid_tok, "n1")
        .await
        .is_err());

    // Valid token without kid falls back to first key, then tests missing nonce, wrong nonce, unverified email
    let now = unix_now();
    let tok_no_nonce = encode(
        &Header::new(Algorithm::HS256),
        &json!({"iss": idp.uri(), "aud": "acme-client", "sub": "u1", "iat": now, "exp": now + 60}),
        &EncodingKey::from_secret(&jwk_secret).unwrap(),
    )
    .unwrap();
    assert!(verifier
        .verify_id_token(&cfg, &tok_no_nonce, "n1")
        .await
        .is_err());

    // Unknown kid while cache is warm & within 15s cooldown hits cooldown branch
    assert!(verifier
        .verify_id_token(&cfg, &unknown_kid_tok, "n1")
        .await
        .is_err());

    let tok_bad_sig = encode(
        &Header::new(Algorithm::HS256),
        &json!({"iss": idp.uri(), "aud": "acme-client", "sub": "u1", "nonce": "n1", "iat": now, "exp": now + 60}),
        &EncodingKey::from_secret(b"wrong-signing-key-00000000000000").unwrap(),
    )
    .unwrap();
    assert!(verifier
        .verify_id_token(&cfg, &tok_bad_sig, "n1")
        .await
        .is_err());

    let tok_wrong_nonce = encode(
        &Header::new(Algorithm::HS256),
        &json!({"iss": idp.uri(), "aud": "acme-client", "sub": "u1", "nonce": "other", "email_verified": true, "iat": now, "exp": now + 60}),
        &EncodingKey::from_secret(&jwk_secret).unwrap(),
    )
    .unwrap();
    assert!(verifier
        .verify_id_token(&cfg, &tok_wrong_nonce, "n1")
        .await
        .is_err());

    let tok_unverified = encode(
        &Header::new(Algorithm::HS256),
        &json!({"iss": idp.uri(), "aud": "acme-client", "sub": "u1", "nonce": "n1", "email_verified": false, "iat": now, "exp": now + 60}),
        &EncodingKey::from_secret(&jwk_secret).unwrap(),
    )
    .unwrap();
    assert!(verifier
        .verify_id_token(&cfg, &tok_unverified, "n1")
        .await
        .is_err());

    // JWKS 500 error on fresh verifier
    cfg.endpoints.jwks_url = format!("{}/jwks-500", idp.uri());
    let fresh_verifier = JwksVerifier::new(http);
    assert!(fresh_verifier
        .verify_id_token(&cfg, &tok_unverified, "n1")
        .await
        .is_err());

    // Route errors: invalid authorization_url, callback query errors, bad token endpoint
    let bad_state = Arc::new(OidcState::try_new(cfg.clone()).unwrap());
    let bad_app = oidc_router(bad_state);
    assert_eq!(
        bad_app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/auth/login")
                    .body(Body::empty())
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    for qs in ["error=access_denied", "state=s", "code=c", "code=c&state=s"] {
        assert_eq!(
            bad_app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/auth/callback?{qs}"))
                        .body(Body::empty())
                        .unwrap()
                )
                .await
                .unwrap()
                .status(),
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(
        bad_app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/auth/callback?code=c&state=s")
                    .header(
                        header::COOKIE,
                        format!("dara_oidc_state={wrong_kind_attempt}")
                    )
                    .body(Body::empty())
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );

    // Token endpoint HTTP 500 -> 401
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&idp)
        .await;
    cfg.endpoints.authorization_url = format!("{}/authorize", idp.uri());
    let err_tok_app = oidc_router(Arc::new(OidcState::try_new(cfg).unwrap()));
    let login = err_tok_app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/auth/login")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let sc = login
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let redir = Url::parse(
        login
            .headers()
            .get(header::LOCATION)
            .unwrap()
            .to_str()
            .unwrap(),
    )
    .unwrap();
    let st = redir.query_pairs().find(|(k, _)| k == "state").unwrap().1;
    let tok_fail = err_tok_app
        .oneshot(
            Request::builder()
                .uri(format!("/auth/callback?code=c&state={st}"))
                .header(header::COOKIE, sc)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(tok_fail.status(), StatusCode::UNAUTHORIZED);

    // Invalid state cookie (decode failure) & attempt JWT used as session cookie (wrong kind)
    let mgr_for_kind =
        dara_oidc::SessionManager::try_new(b"synthetic-32-byte-session-secret-key!!").unwrap();
    let bogus_state_app = oidc_router(Arc::new(
        OidcState::try_new(
            OidcConfig::new(
                "acme-client",
                "secret",
                idp.uri(),
                "http://127.0.0.1:8080/auth/callback",
                b"synthetic-32-byte-session-secret-key!!",
                OidcEndpoints::custom(
                    format!("{}/authorize", idp.uri()),
                    format!("{}/token-bad-json", idp.uri()),
                    format!("{}/jwks-bad-json", idp.uri()),
                ),
            )
            .with_allowed_id_token_algorithms(vec![Algorithm::HS256]),
        )
        .unwrap(),
    ));
    assert_eq!(
        bogus_state_app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/auth/callback?code=c&state=s")
                    .header(header::COOKIE, "dara_oidc_state=not-a-jwt")
                    .body(Body::empty())
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    assert!(mgr_for_kind.verify_session(&wrong_kind_attempt).is_err());

    // JWKS send error & invalid JSON error
    Mock::given(method("GET"))
        .and(path("/jwks-bad-json"))
        .respond_with(ResponseTemplate::new(200).set_body_string("not-json"))
        .mount(&idp)
        .await;
    Mock::given(method("POST"))
        .and(path("/token-bad-json"))
        .respond_with(ResponseTemplate::new(200).set_body_string("not-json"))
        .mount(&idp)
        .await;

    let mut cfg_unreach = OidcConfig::new(
        "acme-client",
        "secret",
        idp.uri(),
        "http://127.0.0.1:8080/auth/callback",
        b"synthetic-32-byte-session-secret-key!!",
        OidcEndpoints::custom(
            format!("{}/authorize", idp.uri()),
            "http://127.0.0.1:1/token",
            "http://127.0.0.1:1/jwks",
        ),
    )
    .with_allowed_id_token_algorithms(vec![Algorithm::HS256]);
    let unreachable_verifier = JwksVerifier::new(reqwest::Client::new());
    let sample_hdr = Header {
        alg: Algorithm::HS256,
        kid: Some("k1".to_string()),
        ..Default::default()
    };
    let sample_tok = encode(
        &sample_hdr,
        &json!({"sub": "u1"}),
        &EncodingKey::from_secret(b"0123456789abcdef0123456789abcdef").unwrap(),
    )
    .unwrap();
    assert!(unreachable_verifier
        .verify_id_token(&cfg_unreach, &sample_tok, "n1")
        .await
        .is_err());
    cfg_unreach.endpoints.jwks_url = format!("{}/jwks-bad-json", idp.uri());
    assert!(unreachable_verifier
        .verify_id_token(&cfg_unreach, &sample_tok, "n1")
        .await
        .is_err());

    // Token endpoint unreachable & bad JSON -> 500
    for token_url in [
        "http://127.0.0.1:1/token".to_string(),
        format!("{}/token-bad-json", idp.uri()),
    ] {
        let cfg_tok = OidcConfig::new(
            "acme-client",
            "secret",
            idp.uri(),
            "http://127.0.0.1:8080/auth/callback",
            b"synthetic-32-byte-session-secret-key!!",
            OidcEndpoints::custom(
                format!("{}/authorize", idp.uri()),
                token_url,
                format!("{}/jwks", idp.uri()),
            ),
        );
        let tok_app = oidc_router(Arc::new(OidcState::try_new(cfg_tok).unwrap()));
        let login_resp = tok_app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/auth/login")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let sc_hdr = login_resp
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string();
        let attempt_jwt = sc_hdr.split('=').nth(1).unwrap();
        assert!(mgr_for_kind.verify_session(attempt_jwt).is_err());
        let redir_u = Url::parse(
            login_resp
                .headers()
                .get(header::LOCATION)
                .unwrap()
                .to_str()
                .unwrap(),
        )
        .unwrap();
        let st_v = redir_u.query_pairs().find(|(k, _)| k == "state").unwrap().1;
        let res_err = tok_app
            .oneshot(
                Request::builder()
                    .uri(format!("/auth/callback?code=c&state={st_v}"))
                    .header(header::COOKIE, sc_hdr)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res_err.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }

    let cookie_err_cfg = OidcConfig::new(
        "c",
        "s",
        "https://idp.example.test",
        "https://app.example.test/cb",
        b"synthetic-32-byte-session-secret-key!!",
        OidcEndpoints::google(),
    );
    assert!(matches!(
        build_cookie_header(&cookie_err_cfg, "bad\nname", "val", 60, "/"),
        Err(OidcError::Http(_))
    ));

    // Empty JWKS array with kid=None covers jwks.keys.first()? None branch
    let jwks_srv = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/jwks-empty"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "keys": [] })))
        .mount(&jwks_srv)
        .await;
    let empty_cfg = OidcConfig::new(
        "c",
        "s",
        jwks_srv.uri(),
        "https://app.example.test/cb",
        b"synthetic-32-byte-session-secret-key!!",
        OidcEndpoints::custom(
            format!("{}/auth", jwks_srv.uri()),
            format!("{}/token", jwks_srv.uri()),
            format!("{}/jwks-empty", jwks_srv.uri()),
        ),
    )
    .with_allowed_id_token_algorithms(vec![Algorithm::HS256]);
    let tok_no_kid = encode(
        &Header {
            alg: Algorithm::HS256,
            kid: None,
            ..Default::default()
        },
        &json!({
            "iss": jwks_srv.uri(),
            "aud": "c",
            "sub": "alice",
            "nonce": "n1",
            "exp": unix_now() + 600
        }),
        &EncodingKey::from_secret(b"secret").unwrap(),
    )
    .unwrap();
    let empty_verifier = JwksVerifier::new(reqwest::Client::new());
    assert!(empty_verifier
        .verify_id_token(&empty_cfg, &tok_no_kid, "n1")
        .await
        .is_err());

    // OidcState::try_new short session_secret error branch
    let short_secret_cfg = OidcConfig::new(
        "c",
        "s",
        "https://idp.example.test",
        "https://app.example.test/cb",
        b"short",
        OidcEndpoints::google(),
    );
    assert!(OidcState::try_new(short_secret_cfg).is_err());

    // Invalid cookie names in login_start, logout_post, and login_callback
    let mut bad_state_cookie_cfg = OidcConfig::new(
        "acme-client",
        "secret",
        idp.uri(),
        "http://127.0.0.1:8080/auth/callback",
        b"synthetic-32-byte-session-secret-key!!",
        OidcEndpoints::custom(
            format!("{}/authorize", idp.uri()),
            format!("{}/token-200", idp.uri()),
            format!("{}/jwks", idp.uri()),
        ),
    )
    .with_allowed_id_token_algorithms(vec![Algorithm::HS256]);
    bad_state_cookie_cfg.state_cookie_name = "bad\nstate".to_string();
    bad_state_cookie_cfg.session_cookie_name = "bad\nsession".to_string();
    let bad_cookie_app = oidc_router(Arc::new(OidcState::try_new(bad_state_cookie_cfg).unwrap()));
    assert_eq!(
        bad_cookie_app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/auth/login")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
            .status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert_eq!(
        bad_cookie_app
            .oneshot(
                Request::builder()
                    .method(axum::http::Method::POST)
                    .uri("/auth/logout")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
            .status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );

    // Callback verify_id_token error (L147) and invalid session_cookie_name error (L158)
    Mock::given(method("POST"))
        .and(path("/token-bad-id"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id_token": "not-a-valid-jwt"
        })))
        .mount(&idp)
        .await;
    let bad_id_cfg = OidcConfig::new(
        "acme-client",
        "secret",
        idp.uri(),
        "http://127.0.0.1:8080/auth/callback",
        b"synthetic-32-byte-session-secret-key!!",
        OidcEndpoints::custom(
            format!("{}/authorize", idp.uri()),
            format!("{}/token-bad-id", idp.uri()),
            format!("{}/jwks", idp.uri()),
        ),
    )
    .with_allowed_id_token_algorithms(vec![Algorithm::HS256]);
    let bad_id_app = oidc_router(Arc::new(OidcState::try_new(bad_id_cfg).unwrap()));
    let login_ok = bad_id_app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/auth/login")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let sc_ok = login_ok
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let loc_ok = Url::parse(
        login_ok
            .headers()
            .get(header::LOCATION)
            .unwrap()
            .to_str()
            .unwrap(),
    )
    .unwrap();
    let st_ok = loc_ok
        .query_pairs()
        .find(|(k, _)| k == "state")
        .unwrap()
        .1
        .into_owned();
    let nonce_ok = loc_ok
        .query_pairs()
        .find(|(k, _)| k == "nonce")
        .unwrap()
        .1
        .into_owned();
    assert_eq!(
        bad_id_app
            .oneshot(
                Request::builder()
                    .uri(format!("/auth/callback?code=c&state={st_ok}"))
                    .header(header::COOKIE, sc_ok.clone())
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );

    let valid_cb_id_tok = encode(
        &Header {
            alg: Algorithm::HS256,
            kid: Some("k1".to_string()),
            ..Default::default()
        },
        &json!({
            "iss": idp.uri(),
            "aud": "acme-client",
            "sub": "alice",
            "email": "alice@example.com",
            "email_verified": true,
            "nonce": nonce_ok,
            "iat": unix_now(),
            "exp": unix_now() + 600
        }),
        &EncodingKey::from_secret(&jwk_secret).unwrap(),
    )
    .unwrap();
    Mock::given(method("POST"))
        .and(path("/token-valid-id"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id_token": valid_cb_id_tok
        })))
        .mount(&idp)
        .await;
    let mut bad_sess_name_cfg = OidcConfig::new(
        "acme-client",
        "secret",
        idp.uri(),
        "http://127.0.0.1:8080/auth/callback",
        b"synthetic-32-byte-session-secret-key!!",
        OidcEndpoints::custom(
            format!("{}/authorize", idp.uri()),
            format!("{}/token-valid-id", idp.uri()),
            format!("{}/jwks", idp.uri()),
        ),
    )
    .with_allowed_id_token_algorithms(vec![Algorithm::HS256]);
    bad_sess_name_cfg.session_cookie_name = "bad\nsession".to_string();
    let bad_sess_app = oidc_router(Arc::new(OidcState::try_new(bad_sess_name_cfg).unwrap()));
    assert_eq!(
        bad_sess_app
            .oneshot(
                Request::builder()
                    .uri(format!("/auth/callback?code=c&state={st_ok}"))
                    .header(header::COOKIE, sc_ok)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
            .status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );

    // RNG failure branches at call 0, 1, and 2 in login_start
    for fail_at in 0..3 {
        let counter = std::sync::atomic::AtomicUsize::new(0);
        let rng_cfg = OidcConfig::new(
            "acme-client",
            "secret",
            idp.uri(),
            "http://127.0.0.1:8080/auth/callback",
            b"synthetic-32-byte-session-secret-key!!",
            OidcEndpoints::custom(
                format!("{}/authorize", idp.uri()),
                format!("{}/token-valid-id", idp.uri()),
                format!("{}/jwks", idp.uri()),
            ),
        );
        let rng_state = OidcState::try_new(rng_cfg).unwrap().with_rng(move |buf| {
            let idx = counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if idx == fail_at {
                Err("entropy unavailable".to_string())
            } else {
                buf.fill(0xAB);
                Ok(())
            }
        });
        let rng_app = oidc_router(Arc::new(rng_state));
        assert_eq!(
            rng_app
                .oneshot(
                    Request::builder()
                        .uri("/auth/login")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap()
                .status(),
            StatusCode::INTERNAL_SERVER_ERROR
        );
    }
}
