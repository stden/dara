#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    collections::{BTreeMap, HashMap},
    net::SocketAddr,
    path::PathBuf,
    process::Command,
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use axum::{http::header, middleware, routing::get, Json, Router};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use dara_config::HttpServerConfig;
use dara_mcp_oauth::{
    compute_s256_challenge, mcp_popup_headers, oauth_router, require_mcp_auth, InMemoryOAuthStore,
    McpOAuthConfig, McpOAuthState, Scope, WriteGuard, WriteGuardConfig,
};
use dara_mcp_server::{
    mcp_router, BoxFuture, McpRequestContext, McpServer, McpServerError, McpServerInfo, McpTool,
    ToolAnnotations, ToolDefinition, ToolName, ToolResult,
};
use dara_notify::{
    hmac_sha256_hex, ChannelName, FanoutDispatcher, Notification, Severity, WebhookAuth,
    WebhookConfig, WebhookNotifier, WebhookSecret,
};
use dara_oidc::{
    oidc_router, oidc_session_middleware, OidcConfig, OidcEndpoints, OidcState, OptionalUser,
};
use dara_rag::{
    chunk_markdown, ChunkConfig, CollectionName, DistanceMetric, DocPath, OpenAiEmbedder,
    QdrantClient,
};
use dara_rate_limit::{
    rate_limit_middleware, IpRateLimiter, ProxyTrust, RateLimitConfig, RateLimitState,
};
use dara_rules_dsl::{generate_js_esm, RuleSet};
use dara_service::{
    bind_tcp_listener, log_requests, probes_router, standard_layers, HttpBind, ReadinessRegistry,
};
use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use serde_json::{json, Value};
use tokio::sync::oneshot;
use url::Url;
use wiremock::{
    matchers::{method, path},
    Mock, MockServer, ResponseTemplate,
};

struct PublishAlertTool {
    def: ToolDefinition,
    guard: tokio::sync::Mutex<WriteGuard>,
    dispatcher: FanoutDispatcher,
}

impl McpTool for PublishAlertTool {
    fn definition(&self) -> &ToolDefinition {
        &self.def
    }

    fn call<'a>(
        &'a self,
        _ctx: &'a McpRequestContext,
        arguments: Value,
    ) -> BoxFuture<'a, Result<ToolResult, McpServerError>> {
        Box::pin(async move {
            let confirmed = arguments
                .get("confirmed")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let message = arguments
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("Acme incident alert");

            let guard_res =
                self.guard
                    .lock()
                    .await
                    .check_and_record(message, confirmed, Instant::now());
            if let Err(err) = guard_res {
                return Ok(ToolResult::error(err.to_string()));
            }

            let note = Notification::new("Acme E2E Alert", message)
                .with_severity(Severity::Warning)
                .with_meta("source", "mcp-e2e");
            let outcomes = self.dispatcher.dispatch_all(&note).await;
            let delivered = outcomes.iter().all(|o| o.result.is_ok());

            Ok(ToolResult::json(json!({
                "delivered": delivered,
                "channels": outcomes.len(),
                "message": message,
            })))
        })
    }
}

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn unix_now() -> i64 {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    i64::try_from(secs).unwrap_or(i64::MAX)
}

#[tokio::test]
async fn e2e_secure_mcp_service_full_stack_over_tcp() {
    // 1. Downstream webhook receiver for WriteGuard-protected MCP mutations
    let webhook_srv = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/hooks/alerts"))
        .respond_with(ResponseTemplate::new(202).set_body_json(json!({ "accepted": true })))
        .mount(&webhook_srv)
        .await;

    let webhook_secret = WebhookSecret::try_new("synthetic-webhook-hmac-secret").unwrap();
    let webhook_cfg = WebhookConfig::try_new(
        ChannelName::try_new("alerts-webhook").unwrap(),
        &format!("{}/hooks/alerts", webhook_srv.uri()),
    )
    .unwrap()
    .with_auth(WebhookAuth::HmacSha256 {
        header_name: "X-Dara-Signature".to_string(),
        secret: webhook_secret.clone(),
    });
    let dispatcher = FanoutDispatcher::new(vec![Arc::new(
        WebhookNotifier::try_new(webhook_cfg).unwrap(),
    )]);

    // 2. MCP Server with WriteGuard + Notifier
    let tool = Arc::new(PublishAlertTool {
        def: ToolDefinition {
            name: ToolName::try_new("publish_alert").unwrap(),
            title: Some("Publish Alert".to_string()),
            description: "Send a confirmed alert to configured channels".to_string(),
            input_schema: json!({
                "type": "object",
                "required": ["confirmed", "message"],
                "properties": {
                    "confirmed": { "type": "boolean" },
                    "message": { "type": "string" }
                }
            }),
            output_schema: None,
            annotations: Some(ToolAnnotations::mutating()),
        },
        guard: tokio::sync::Mutex::new(WriteGuard::new(WriteGuardConfig {
            max_operations: 10,
            window: Duration::from_secs(60),
            max_chars: 1024,
        })),
        dispatcher,
    });
    let mcp_info = McpServerInfo::try_new("acme-e2e-mcp", "Acme E2E MCP", "0.1.0").unwrap();
    let mcp_server = Arc::new(McpServer::builder(mcp_info).tool(tool).build().unwrap());

    // 3. Bind ephemeral TCP listener via dara-config + dara-service
    let bind_cfg = HttpServerConfig::try_new("127.0.0.1", 8080).unwrap();
    let mut bind = HttpBind::from(&bind_cfg);
    bind.port = 0;
    let listener = bind_tcp_listener(&bind).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{addr}");

    // 4. Configure OAuth 2.1 + Rate Limiter + Probes + Full Axum router
    let mut consent_bytes = [0u8; 24];
    getrandom::getrandom(&mut consent_bytes).unwrap();
    let consent_passphrase = URL_SAFE_NO_PAD.encode(consent_bytes);

    let oauth_cfg = McpOAuthConfig::try_new(
        &base_url,
        &format!("{base_url}/mcp"),
        "Acme E2E MCP",
        vec![
            Scope::try_new("mcp:read").unwrap(),
            Scope::try_new("mcp:write").unwrap(),
        ],
    )
    .unwrap()
    .with_consent_secret(&consent_passphrase)
    .unwrap();
    let oauth_state =
        Arc::new(McpOAuthState::try_new(oauth_cfg, Arc::new(InMemoryOAuthStore::new())).unwrap());

    let rate_cfg = RateLimitConfig::try_new(8, Duration::from_secs(60)).unwrap();
    let rate_state = RateLimitState::new(Arc::new(IpRateLimiter::new(rate_cfg)), ProxyTrust::None);

    let mcp_routes = mcp_router(mcp_server)
        .layer(middleware::from_fn_with_state(
            oauth_state.clone(),
            require_mcp_auth,
        ))
        .layer(middleware::from_fn(mcp_popup_headers))
        .layer(middleware::from_fn_with_state(
            rate_state,
            rate_limit_middleware,
        ));

    let readiness =
        ReadinessRegistry::new("acme-e2e").with_critical_check("store", || async { true });
    let app = Router::new()
        .merge(probes_router(readiness))
        .merge(oauth_router(oauth_state))
        .merge(mcp_routes)
        .layer(standard_layers(Duration::from_secs(5)))
        .layer(middleware::from_fn(log_requests));

    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
    let srv_handle = tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(async move {
            let _ = shutdown_rx.await;
        })
        .await
    });

    // 5. Real reqwest HTTP client driving full E2E flow over TCP
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();

    // 5a. Probes
    let health = http.get(format!("{base_url}/health")).send().await.unwrap();
    assert_eq!(health.status(), 200);
    let ready = http.get(format!("{base_url}/readyz")).send().await.unwrap();
    assert_eq!(ready.status(), 200);

    // 5b. Unauthenticated /mcp rejected with 401 + WWW-Authenticate
    let unauth = http
        .post(format!("{base_url}/mcp"))
        .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }))
        .send()
        .await
        .unwrap();
    assert_eq!(unauth.status(), 401);
    assert!(unauth.headers().contains_key("www-authenticate"));

    // 5c. OAuth Discovery
    let as_meta: Value = http
        .get(format!("{base_url}/.well-known/oauth-authorization-server"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(as_meta["issuer"], base_url);

    let pr_meta: Value = http
        .get(format!("{base_url}/.well-known/oauth-protected-resource"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(pr_meta["resource"], format!("{base_url}/mcp"));

    // 5d. Dynamic Client Registration
    let redirect_uri = "http://127.0.0.1:54199/callback";
    let reg: Value = http
        .post(format!("{base_url}/register"))
        .json(&json!({
            "client_name": "Acme E2E CLI",
            "redirect_uris": [redirect_uri],
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let client_id = reg["client_id"].as_str().unwrap().to_string();

    // 5e. /authorize + /consent + /token (PKCE S256)
    let verifier = "synthetic_e2e_pkce_verifier_with_more_than_43_chars_987654321";
    let challenge = compute_s256_challenge(verifier);
    let auth_res = http
        .get(format!("{base_url}/authorize"))
        .query(&[
            ("response_type", "code"),
            ("client_id", client_id.as_str()),
            ("redirect_uri", redirect_uri),
            ("code_challenge", challenge.as_str()),
            ("code_challenge_method", "S256"),
            ("state", "e2e-state-1"),
            ("scope", "mcp:read mcp:write"),
        ])
        .send()
        .await
        .unwrap();
    assert_eq!(auth_res.status(), 303);
    let cookie = auth_res
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let consent_path = auth_res
        .headers()
        .get(header::LOCATION)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let consent_url = Url::parse(&format!("{base_url}{consent_path}")).unwrap();
    let nonce = consent_url
        .query_pairs()
        .find(|(k, _)| k == "request")
        .map(|(_, v)| v.into_owned())
        .unwrap();

    let consent_get = http
        .get(format!("{base_url}{consent_path}"))
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(consent_get.status(), 200);
    let consent_html = consent_get.text().await.unwrap();
    assert!(consent_html.contains("Acme E2E MCP"));

    let consent_post = http
        .post(format!("{base_url}/consent"))
        .header(header::COOKIE, &cookie)
        .header(header::ORIGIN, &base_url)
        .form(&[
            ("request", nonce.as_str()),
            ("secret", consent_passphrase.as_str()),
            ("decision", "approve"),
        ])
        .send()
        .await
        .unwrap();
    assert_eq!(consent_post.status(), 303);
    let cb_url = Url::parse(
        consent_post
            .headers()
            .get(header::LOCATION)
            .unwrap()
            .to_str()
            .unwrap(),
    )
    .unwrap();
    let cb_pairs: HashMap<_, _> = cb_url.query_pairs().into_owned().collect();
    let code = cb_pairs.get("code").unwrap().clone();
    assert_eq!(
        cb_pairs.get("state").map(String::as_str),
        Some("e2e-state-1")
    );

    let token_res: Value = http
        .post(format!("{base_url}/token"))
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", redirect_uri),
            ("client_id", client_id.as_str()),
            ("code_verifier", verifier),
        ])
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let access_token = token_res["access_token"].as_str().unwrap().to_string();
    let refresh_token = token_res["refresh_token"].as_str().unwrap().to_string();

    // 5f. Authenticated MCP lifecycle over live TCP
    let init_res = http
        .post(format!("{base_url}/mcp"))
        .bearer_auth(&access_token)
        .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }))
        .send()
        .await
        .unwrap();
    assert_eq!(init_res.status(), 200);
    let init_body: Value = init_res.json().await.unwrap();
    assert_eq!(init_body["result"]["serverInfo"]["name"], "acme-e2e-mcp");

    // WriteGuard rejects unconfirmed write
    let blocked_call: Value = http
        .post(format!("{base_url}/mcp"))
        .bearer_auth(&access_token)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "publish_alert",
                "arguments": { "confirmed": false, "message": "should fail guard" }
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(blocked_call["result"]["isError"], true);
    assert!(webhook_srv.received_requests().await.unwrap().is_empty());

    // Confirmed write delivers signed HMAC webhook notification
    let ok_call: Value = http
        .post(format!("{base_url}/mcp"))
        .bearer_auth(&access_token)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "publish_alert",
                "arguments": { "confirmed": true, "message": "Deployment verified" }
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(ok_call["result"]["structuredContent"]["delivered"], true);

    let received = webhook_srv.received_requests().await.unwrap();
    assert_eq!(received.len(), 1);
    let expected_sig = format!(
        "sha256={}",
        hmac_sha256_hex(webhook_secret.as_str().as_bytes(), &received[0].body)
    );
    assert_eq!(
        received[0]
            .headers
            .get("x-dara-signature")
            .unwrap()
            .to_str()
            .unwrap(),
        expected_sig
    );

    // 5g. Refresh rotation + replay detection revoking lineage
    let rotated: Value = http
        .post(format!("{base_url}/token"))
        .form(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token.as_str()),
            ("client_id", client_id.as_str()),
        ])
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let rotated_access = rotated["access_token"].as_str().unwrap().to_string();

    let tools_list = http
        .post(format!("{base_url}/mcp"))
        .bearer_auth(&rotated_access)
        .json(&json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/list" }))
        .send()
        .await
        .unwrap();
    assert_eq!(tools_list.status(), 200);

    let replay = http
        .post(format!("{base_url}/token"))
        .form(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token.as_str()),
            ("client_id", client_id.as_str()),
        ])
        .send()
        .await
        .unwrap();
    assert_eq!(replay.status(), 400);

    let revoked_check = http
        .post(format!("{base_url}/mcp"))
        .bearer_auth(&rotated_access)
        .json(&json!({ "jsonrpc": "2.0", "id": 5, "method": "tools/list" }))
        .send()
        .await
        .unwrap();
    assert_eq!(revoked_check.status(), 401);

    // 5h. Rate limiter burst triggers 429 + Retry-After + ProblemDetails
    // Earlier requests to /mcp used 7 of the 8-request window; 8th succeeds, 9th returns 429.
    let mut saw_429 = false;
    for _ in 0..4 {
        let resp = http.post(format!("{base_url}/mcp")).send().await.unwrap();
        if resp.status() == 429 {
            assert!(resp.headers().contains_key("retry-after"));
            let body: Value = resp.json().await.unwrap();
            assert_eq!(body["status"], 429);
            saw_429 = true;
            break;
        }
    }
    assert!(saw_429);

    // 5i. Graceful shutdown
    let _ = shutdown_tx.send(());
    srv_handle.await.unwrap().unwrap();
}

#[tokio::test]
async fn e2e_oidc_browser_login_session_and_logout_over_tcp() {
    let idp = MockServer::start().await;

    let mut jwk_secret = [0u8; 32];
    getrandom::getrandom(&mut jwk_secret).unwrap();
    let jwk_k = URL_SAFE_NO_PAD.encode(jwk_secret);

    Mock::given(method("GET"))
        .and(path("/jwks"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "keys": [{
                "kty": "oct",
                "alg": "HS256",
                "kid": "e2e-key-1",
                "k": jwk_k,
            }]
        })))
        .mount(&idp)
        .await;

    let listener = bind_tcp_listener(&HttpBind::new("127.0.0.1", 0))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{addr}");

    let endpoints = OidcEndpoints::custom(
        format!("{}/authorize", idp.uri()),
        format!("{}/token", idp.uri()),
        format!("{}/jwks", idp.uri()),
    );
    let config = OidcConfig::new(
        "acme-e2e-client",
        "synthetic-e2e-secret",
        idp.uri(),
        format!("{base_url}/auth/callback"),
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

    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
    let srv_handle = tokio::spawn(async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = shutdown_rx.await;
            })
            .await
    });

    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();

    // 1. Unauthenticated checks
    let opt_anon: Value = http
        .get(format!("{base_url}/optional"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(opt_anon["authenticated"], false);
    assert_eq!(
        http.get(format!("{base_url}/auth/me"))
            .send()
            .await
            .unwrap()
            .status(),
        401
    );

    // 2. /auth/login issues CSRF state cookie and redirects to IdP
    let login_res = http
        .get(format!("{base_url}/auth/login"))
        .send()
        .await
        .unwrap();
    assert_eq!(login_res.status(), 303);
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
    let idp_redirect = Url::parse(
        login_res
            .headers()
            .get(header::LOCATION)
            .unwrap()
            .to_str()
            .unwrap(),
    )
    .unwrap();
    let params: HashMap<_, _> = idp_redirect.query_pairs().into_owned().collect();
    let csrf_state = params.get("state").unwrap().clone();
    let nonce = params.get("nonce").unwrap().clone();

    let mut jwt_hdr = Header::new(Algorithm::HS256);
    jwt_hdr.kid = Some("e2e-key-1".to_string());
    let now = unix_now();
    let id_token = encode(
        &jwt_hdr,
        &json!({
            "iss": idp.uri(),
            "aud": "acme-e2e-client",
            "sub": "usr-alice",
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
            "access_token": "idp-e2e-token",
            "token_type": "Bearer",
            "id_token": id_token,
        })))
        .mount(&idp)
        .await;

    // 3. /auth/callback exchanges code, verifies JWKS, and mints HttpOnly session cookie
    let cb_res = http
        .get(format!("{base_url}/auth/callback"))
        .query(&[
            ("code", "synthetic-auth-code"),
            ("state", csrf_state.as_str()),
        ])
        .header(header::COOKIE, &state_cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(cb_res.status(), 303);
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
        .to_string();
    assert!(session_cookie.contains("HttpOnly"));
    let cookie_pair = session_cookie.split(';').next().unwrap().to_string();

    // 4. Authenticated session endpoints
    let me_res = http
        .get(format!("{base_url}/auth/me"))
        .header(header::COOKIE, &cookie_pair)
        .send()
        .await
        .unwrap();
    assert_eq!(me_res.status(), 200);
    let me_json: Value = me_res.json().await.unwrap();
    assert_eq!(me_json["email"], "alice@example.com");

    let opt_auth: Value = http
        .get(format!("{base_url}/optional"))
        .header(header::COOKIE, &cookie_pair)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(opt_auth["authenticated"], true);

    // 5. Logout clears session cookie
    let logout_res = http
        .post(format!("{base_url}/auth/logout"))
        .header(header::COOKIE, &cookie_pair)
        .send()
        .await
        .unwrap();
    assert_eq!(logout_res.status(), 204);
    assert!(logout_res
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .contains("Max-Age=0"));

    assert_eq!(
        http.get(format!("{base_url}/auth/me"))
            .send()
            .await
            .unwrap()
            .status(),
        401
    );

    let _ = shutdown_tx.send(());
    srv_handle.await.unwrap().unwrap();
}

#[tokio::test]
async fn e2e_rag_pipeline_and_rules_dsl_cross_language_node_execution() {
    // Part A: Full RAG chunking -> OpenAI embeddings -> Qdrant idempotent indexing & search
    let srv = MockServer::start().await;
    let doc_path = DocPath::from("docs/acme-e2e.md");
    let markdown = "\
# Acme E2E Runbook

## Provisioning

Allocate tenant workspaces with deterministic configuration checks.

## Verification

Run smoke probes and verify embedding vectors before promotion.
";
    let cfg = ChunkConfig::new(80, 15);
    let chunks = chunk_markdown(&doc_path, markdown, &cfg);
    assert!(chunks.len() >= 2);
    let col = CollectionName::from("acme_e2e");

    Mock::given(method("GET"))
        .and(path("/collections/acme_e2e"))
        .respond_with(ResponseTemplate::new(404))
        .up_to_n_times(1)
        .mount(&srv)
        .await;
    Mock::given(method("GET"))
        .and(path("/collections/acme_e2e"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "status": "ok" })))
        .mount(&srv)
        .await;
    Mock::given(method("PUT"))
        .and(path("/collections/acme_e2e"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "result": true })))
        .mount(&srv)
        .await;
    Mock::given(method("POST"))
        .and(path("/collections/acme_e2e/points/scroll"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "result": { "points": [] }
        })))
        .up_to_n_times(1)
        .mount(&srv)
        .await;

    let mut data_items = Vec::with_capacity(chunks.len());
    for idx in 0..chunks.len() {
        data_items.push(json!({
            "index": idx,
            "embedding": [0.1 * ((idx + 1) as f64), 0.25, 0.5],
        }));
    }
    Mock::given(method("POST"))
        .and(path("/v1/embeddings"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": data_items
        })))
        .up_to_n_times(1)
        .mount(&srv)
        .await;
    Mock::given(method("PUT"))
        .and(path("/collections/acme_e2e/points"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "status": "ok" })))
        .mount(&srv)
        .await;

    let embedder = OpenAiEmbedder::try_new(
        srv.uri(),
        Some("synthetic-openai-key"),
        "text-embedding-3-small",
    )
    .unwrap();
    let qdrant = QdrantClient::try_new(srv.uri(), None).unwrap();
    assert!(qdrant
        .ensure_collection(&col, 3, DistanceMetric::Cosine)
        .await
        .unwrap());

    let mut meta = BTreeMap::new();
    meta.insert("tier".to_string(), "e2e".to_string());
    let first = qdrant
        .index_document(&col, &doc_path, markdown, &meta, &cfg, &embedder)
        .await
        .unwrap();
    assert_eq!(first.total_chunks, chunks.len());
    assert_eq!(first.upserted_chunks, chunks.len());
    assert_eq!(first.unchanged_chunks, 0);

    // Second run reports all chunks already present -> 0 upserted (idempotent)
    let existing_points: Vec<Value> = chunks.iter().map(|c| json!({ "id": c.point_id })).collect();
    Mock::given(method("POST"))
        .and(path("/collections/acme_e2e/points/scroll"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "result": { "points": existing_points }
        })))
        .mount(&srv)
        .await;
    let second = qdrant
        .index_document(&col, &doc_path, markdown, &meta, &cfg, &embedder)
        .await
        .unwrap();
    assert_eq!(second.total_chunks, chunks.len());
    assert_eq!(second.unchanged_chunks, chunks.len());
    assert_eq!(second.upserted_chunks, 0);

    Mock::given(method("POST"))
        .and(path("/v1/embeddings"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [{ "index": 0, "embedding": [0.1, 0.25, 0.5] }]
        })))
        .mount(&srv)
        .await;
    Mock::given(method("POST"))
        .and(path("/collections/acme_e2e/points/search"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "result": [{
                "id": chunks[0].point_id,
                "score": 0.97,
                "payload": {
                    "doc_path": "docs/acme-e2e.md",
                    "chunk_index": 0,
                    "headings": chunks[0].headings,
                    "text": chunks[0].text,
                    "metadata": { "tier": "e2e" }
                }
            }]
        })))
        .mount(&srv)
        .await;
    let hits = qdrant
        .search(&col, "smoke probes", &embedder, 3, Some(0.5))
        .await
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].doc_path, doc_path);
    assert_eq!(
        hits[0].metadata.get("tier").map(String::as_str),
        Some("e2e")
    );

    // Part B: Cross-language parity — Rust pricing-rules.json -> generated ESM -> real Node.js execution
    let raw_rules = include_str!("../../dara-rules-dsl/examples/pricing-rules.json");
    let ruleset = RuleSet::from_json_str(raw_rules).unwrap();
    assert_eq!(ruleset.verify_examples().unwrap(), 8);
    let js_module = generate_js_esm(&ruleset).unwrap();

    let mut suffix_bytes = [0u8; 8];
    getrandom::getrandom(&mut suffix_bytes).unwrap();
    let suffix = URL_SAFE_NO_PAD.encode(suffix_bytes);
    let dir = TempDirGuard(std::env::temp_dir().join(format!("dara-rules-e2e-{suffix}")));
    std::fs::create_dir_all(&dir.0).unwrap();
    let rules_mjs = dir.0.join("pricing.mjs");
    let harness_mjs = dir.0.join("verify.mjs");
    std::fs::write(&rules_mjs, js_module).unwrap();
    std::fs::write(
        &harness_mjs,
        "import assert from 'node:assert/strict';\n\
         import {\n\
           addonTotalCents,\n\
           effectiveDiscountBps,\n\
           enterpriseSlaEligible,\n\
           netSubscriptionCents,\n\
         } from './pricing.mjs';\n\
         assert.equal(effectiveDiscountBps({ seats: 5, annual_plan: false }), 0);\n\
         assert.equal(effectiveDiscountBps({ seats: 25, annual_plan: true }), 2000);\n\
         assert.equal(effectiveDiscountBps({ seats: 150, annual_plan: true }), 3000);\n\
         assert.equal(netSubscriptionCents({ seats: 5, unit_cents: 2000, annual_plan: false }), 10000);\n\
         assert.equal(netSubscriptionCents({ seats: 25, unit_cents: 2000, annual_plan: true }), 40000);\n\
         assert.equal(enterpriseSlaEligible({ seats: 49, annual_plan: true }), false);\n\
         assert.equal(enterpriseSlaEligible({ seats: 50, annual_plan: true }), true);\n\
         assert.equal(addonTotalCents({ addons: [500, 1500, 2500] }), 4500);\n\
         console.log('OK: 8 cross-language Node assertions passed');\n",
    )
    .unwrap();

    let node_out = Command::new("node")
        .arg(&harness_mjs)
        .output()
        .expect("node binary must be available for cross-language E2E test");
    assert!(
        node_out.status.success(),
        "node verification failed: {}",
        String::from_utf8_lossy(&node_out.stderr)
    );
    assert!(String::from_utf8_lossy(&node_out.stdout).contains("8 cross-language Node assertions"));
}
