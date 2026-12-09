#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use axum::{
    body::Body,
    extract::State,
    http::{header, Method, Request, StatusCode},
    middleware,
    routing::post,
    Json, Router,
};
use dara_mcp_oauth::{
    compute_s256_challenge, is_valid_redirect_uri, mcp_popup_headers, oauth_router,
    require_mcp_auth, InMemoryOAuthStore, McpAuthRejection, McpOAuthConfig, McpOAuthState,
    McpPrincipal, Scope, WriteGuard, WriteGuardConfig, WriteGuardError,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;
use url::Url;

fn build_test_app() -> Router {
    let config = McpOAuthConfig::try_new(
        "https://auth.example.test",
        "https://auth.example.test/mcp",
        "Acme Workspace MCP",
        vec![
            Scope::try_new("mcp:read").unwrap(),
            Scope::try_new("mcp:write").unwrap(),
        ],
    )
    .unwrap()
    .with_consent_secret("synthetic-operator-passphrase");

    let state = Arc::new(McpOAuthState::new(
        config,
        Arc::new(InMemoryOAuthStore::new()),
    ));

    let mcp_protected = Router::new()
        .route(
            "/mcp",
            post(
                |State(st): State<Arc<McpOAuthState>>,
                 principal: McpPrincipal,
                 Json(payload): Json<Value>| async move {
                    if payload.get("action").and_then(Value::as_str) == Some("write") {
                        principal.require_scope(&st.config, "mcp:write")?;
                    }
                    Ok::<_, McpAuthRejection>(Json(json!({
                        "client_id": principal.client_id,
                        "grant_id": principal.grant_id,
                        "scopes": principal.scopes,
                    })))
                },
            ),
        )
        .layer(middleware::from_fn_with_state(
            state.clone(),
            require_mcp_auth,
        ))
        .layer(middleware::from_fn(mcp_popup_headers))
        .with_state(state.clone());

    Router::new()
        .merge(oauth_router(state))
        .merge(mcp_protected)
}

async fn read_json(res: axum::response::Response) -> Value {
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

async fn complete_pkce_grant(app: &Router, client_id: &str, scope: &str) -> (String, String) {
    let verifier = "synthetic_pkce_verifier_string_with_at_least_43_chars_abcdef0123";
    let challenge = compute_s256_challenge(verifier);
    let redirect_uri = "http://127.0.0.1:54123/callback";

    let auth_uri = format!(
        "/authorize?response_type=code&client_id={client_id}&redirect_uri={}&code_challenge={challenge}&code_challenge_method=S256&state=xyz-state&scope={}",
        url::form_urlencoded::byte_serialize(redirect_uri.as_bytes()).collect::<String>(),
        url::form_urlencoded::byte_serialize(scope.as_bytes()).collect::<String>(),
    );

    let auth_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(auth_uri)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(auth_res.status(), StatusCode::SEE_OTHER);
    let set_cookie = auth_res
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let consent_loc = auth_res
        .headers()
        .get(header::LOCATION)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let nonce = Url::parse(&format!("https://auth.example.test{consent_loc}"))
        .unwrap()
        .query_pairs()
        .find(|(k, _)| k == "request")
        .map(|(_, v)| v.into_owned())
        .unwrap();

    // GET /consent renders escaped HTML
    let get_consent = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(&consent_loc)
                .header(header::COOKIE, &set_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(get_consent.status(), StatusCode::OK);
    let html_bytes = get_consent.into_body().collect().await.unwrap().to_bytes();
    let html = String::from_utf8(html_bytes.to_vec()).unwrap();
    assert!(html.contains("Acme Workspace MCP"));
    assert!(html.contains("&lt;Alice&gt;"));

    // POST /consent approves and redirects with single-use code
    let form_body: String = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("request", &nonce)
        .append_pair("secret", "synthetic-operator-passphrase")
        .append_pair("decision", "approve")
        .finish();
    let post_consent = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/consent")
                .header(header::ORIGIN, "https://auth.example.test")
                .header(header::COOKIE, &set_cookie)
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(form_body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(post_consent.status(), StatusCode::SEE_OTHER);
    let callback = Url::parse(
        post_consent
            .headers()
            .get(header::LOCATION)
            .unwrap()
            .to_str()
            .unwrap(),
    )
    .unwrap();
    let pairs: std::collections::HashMap<_, _> = callback.query_pairs().into_owned().collect();
    assert_eq!(pairs.get("state").map(String::as_str), Some("xyz-state"));
    let code = pairs.get("code").unwrap().clone();

    // POST /token exchanges code + PKCE verifier
    let token_form = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("grant_type", "authorization_code")
        .append_pair("client_id", client_id)
        .append_pair("code", &code)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("code_verifier", verifier)
        .finish();
    let token_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/token")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(token_form.clone()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(token_res.status(), StatusCode::OK);
    let tok_json = read_json(token_res).await;

    // Single-use code replay must fail
    let code_replay = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/token")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(token_form))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(code_replay.status(), StatusCode::BAD_REQUEST);

    (
        tok_json["access_token"].as_str().unwrap().to_string(),
        tok_json["refresh_token"].as_str().unwrap().to_string(),
    )
}

#[tokio::test]
async fn full_oauth_21_lifecycle_discovery_dcr_pkce_rotation_replay_and_revoke() {
    let app = build_test_app();

    // 1. Discovery metadata & popup headers
    let prm = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/.well-known/oauth-protected-resource/mcp")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(prm.status(), StatusCode::OK);
    assert_eq!(
        prm.headers().get("cross-origin-opener-policy").unwrap(),
        "unsafe-none"
    );
    assert_eq!(
        prm.headers().get("cross-origin-resource-policy").unwrap(),
        "cross-origin"
    );
    let prm_json = read_json(prm).await;
    assert_eq!(prm_json["resource"], "https://auth.example.test/mcp");

    let asm = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/.well-known/oauth-authorization-server")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(asm.status(), StatusCode::OK);
    let asm_json = read_json(asm).await;
    assert_eq!(
        asm_json["code_challenge_methods_supported"],
        json!(["S256"])
    );

    // 2. Unauthenticated /mcp returns 401 with RFC 9728 WWW-Authenticate header
    let unauth_mcp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/mcp")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"action":"read"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauth_mcp.status(), StatusCode::UNAUTHORIZED);
    let www_auth = unauth_mcp
        .headers()
        .get(header::WWW_AUTHENTICATE)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(www_auth.contains("https://auth.example.test/.well-known/oauth-protected-resource/mcp"));

    // 3. Dynamic Client Registration (with HTML-escapable synthetic client name)
    let reg_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/register")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "client_name": "Acme Desktop <Alice>",
                        "redirect_uris": ["http://127.0.0.1:54123/callback"],
                        "token_endpoint_auth_method": "none"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(reg_res.status(), StatusCode::CREATED);
    let client_id = read_json(reg_res).await["client_id"]
        .as_str()
        .unwrap()
        .to_string();

    // 4. Complete PKCE S256 grant with read+write scopes
    let (access_1, refresh_1) = complete_pkce_grant(&app, &client_id, "mcp:read mcp:write").await;

    // 5. Access protected /mcp route
    let mcp_ok = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/mcp")
                .header(header::AUTHORIZATION, format!("Bearer {access_1}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"action":"write"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(mcp_ok.status(), StatusCode::OK);
    assert_eq!(read_json(mcp_ok).await["client_id"], client_id);

    // 6. Refresh token rotation (narrowing scope to mcp:read)
    let refresh_form_1 = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("grant_type", "refresh_token")
        .append_pair("client_id", &client_id)
        .append_pair("refresh_token", &refresh_1)
        .append_pair("scope", "mcp:read")
        .finish();
    let rot_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/token")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(refresh_form_1.clone()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rot_res.status(), StatusCode::OK);
    let rot_json = read_json(rot_res).await;
    let access_2 = rot_json["access_token"].as_str().unwrap().to_string();

    // Old access_1 was invalidated during rotation
    let old_access_try = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/mcp")
                .header(header::AUTHORIZATION, format!("Bearer {access_1}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"action":"read"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(old_access_try.status(), StatusCode::UNAUTHORIZED);

    // Narrowed access_2 can read, but returns 403 insufficient_scope on write
    let write_denied = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/mcp")
                .header(header::AUTHORIZATION, format!("Bearer {access_2}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"action":"write"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(write_denied.status(), StatusCode::FORBIDDEN);

    // 7. Replay detection: re-submitting refresh_1 revokes the entire grant lineage (invalidating access_2!)
    let replay_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/token")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(refresh_form_1))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(replay_res.status(), StatusCode::BAD_REQUEST);
    let replay_json = read_json(replay_res).await;
    assert_eq!(replay_json["error"], "invalid_grant");

    let revoked_access_2 = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/mcp")
                .header(header::AUTHORIZATION, format!("Bearer {access_2}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"action":"read"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(revoked_access_2.status(), StatusCode::UNAUTHORIZED);

    // 8. Fresh grant + explicit POST /revoke
    let (access_3, _refresh_3) = complete_pkce_grant(&app, &client_id, "mcp:read").await;
    let revoke_form = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("client_id", &client_id)
        .append_pair("token", &access_3)
        .finish();
    let rev_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/revoke")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(revoke_form))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rev_res.status(), StatusCode::OK);

    let after_revoke = app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/mcp")
                .header(header::AUTHORIZATION, format!("Bearer {access_3}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"action":"read"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(after_revoke.status(), StatusCode::UNAUTHORIZED);
}

#[test]
fn redirect_uri_and_write_guard_enforce_invariants() {
    assert!(is_valid_redirect_uri("https://client.example.com/oauth/cb"));
    assert!(is_valid_redirect_uri("http://127.0.0.1:8765/cb"));
    assert!(is_valid_redirect_uri("http://localhost:3000/cb"));
    assert!(!is_valid_redirect_uri("http://client.example.com/oauth/cb"));
    assert!(!is_valid_redirect_uri("https://client.example.com/cb#frag"));
    assert!(!is_valid_redirect_uri(
        "https://alice:pw@client.example.com/cb"
    ));

    let mut guard = WriteGuard::new(WriteGuardConfig {
        max_operations: 2,
        window: Duration::from_secs(60),
        max_chars: 12,
    });
    let t0 = Instant::now();

    assert_eq!(
        guard.check_and_record("hello", false, t0),
        Err(WriteGuardError::ConfirmationRequired)
    );
    assert_eq!(
        guard.check_and_record("   ", true, t0),
        Err(WriteGuardError::EmptyInput)
    );
    assert!(matches!(
        guard.check_and_record("this string exceeds twelve chars", true, t0),
        Err(WriteGuardError::InputTooLong { .. })
    ));

    let id1 = guard.check_and_record("update #1", true, t0).unwrap();
    let id2 = guard
        .check_and_record("update #2", true, t0 + Duration::from_secs(10))
        .unwrap();
    assert!(id2 > id1);

    assert!(matches!(
        guard.check_and_record("update #3", true, t0 + Duration::from_secs(20)),
        Err(WriteGuardError::RateLimited { .. })
    ));

    // After sliding window elapses, quota recovers
    assert!(guard
        .check_and_record("update #4", true, t0 + Duration::from_secs(61))
        .is_ok());

    #[cfg(feature = "sqlx-postgres")]
    {
        assert!(dara_mcp_oauth::POSTGRES_SCHEMA_SQL.contains("CREATE TABLE IF NOT EXISTS"));
    }
}
