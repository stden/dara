use std::{
    collections::HashMap,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    body::Body,
    http::{header, Method, Request, StatusCode},
    routing::get,
    Router,
};
use dara_mcp_oauth::{
    compute_s256_challenge, escape_html, is_valid_redirect_uri, mcp_popup_headers, oauth_router,
    require_mcp_auth, verify_pkce_s256, AuthCodeRecord, ClientId, ClientRecord, ConsentAuth,
    ConsentDecision, ConsentSession, GrantId, GrantType, InMemoryOAuthStore, KeyedWriteGuard,
    McpOAuthConfig, McpOAuthState, McpPrincipal, OAuthConfigError, OAuthErrorCode, OAuthStore,
    OAuthStoreError, RefreshOutcome, Scope, SecretPassphrase, StoreFuture, TokenHash, TokenRecord,
    WriteGuard, WriteGuardConfig, WriteGuardError,
};
use http_body_util::BodyExt;
use serde_json::json;
use tower::ServiceExt;

fn unix_now() -> i64 {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    i64::try_from(secs).unwrap_or(i64::MAX)
}

#[derive(Default)]
struct FailingStore {
    fail_get_consent: bool,
    fail_take_consent_none: bool,
    bad_redirect_in_consent: bool,
    wrong_client_or_resource_code: bool,
}

impl OAuthStore for FailingStore {
    fn save_client<'a>(
        &'a self,
        _client: ClientRecord,
        _ttl_secs: i64,
        _max_clients: usize,
    ) -> StoreFuture<'a, Result<(), OAuthStoreError>> {
        Box::pin(async { Err(OAuthStoreError::Backend("save_client boom".to_string())) })
    }

    fn get_client<'a>(
        &'a self,
        client_id: &'a ClientId,
    ) -> StoreFuture<'a, Result<Option<ClientRecord>, OAuthStoreError>> {
        let id = client_id.clone();
        Box::pin(async move {
            if id.as_str() == "bad-store-client" {
                Ok(Some(ClientRecord {
                    client_id: id,
                    client_id_issued_at: 1,
                    token_endpoint_auth_method: "none".to_string(),
                    grant_types: vec!["authorization_code".to_string()],
                    response_types: vec!["code".to_string()],
                    redirect_uris: vec!["http://127.0.0.1:5000/cb".to_string()],
                    scope: "mcp:read".to_string(),
                    client_name: None,
                }))
            } else {
                Ok(None)
            }
        })
    }

    fn save_consent<'a>(
        &'a self,
        _nonce_hash: &'a TokenHash,
        _session: ConsentSession,
        _ttl_secs: i64,
    ) -> StoreFuture<'a, Result<(), OAuthStoreError>> {
        Box::pin(async { Err(OAuthStoreError::Backend("save_consent boom".to_string())) })
    }

    fn get_consent<'a>(
        &'a self,
        _nonce_hash: &'a TokenHash,
    ) -> StoreFuture<'a, Result<Option<ConsentSession>, OAuthStoreError>> {
        let fail = self.fail_get_consent;
        let bad_redir = self.bad_redirect_in_consent;
        Box::pin(async move {
            if fail {
                return Err(OAuthStoreError::Backend("get_consent boom".to_string()));
            }
            Ok(Some(ConsentSession {
                client: ClientRecord {
                    client_id: ClientId::from("bad-store-client"),
                    client_id_issued_at: 1,
                    token_endpoint_auth_method: "none".to_string(),
                    grant_types: vec!["authorization_code".to_string()],
                    response_types: vec!["code".to_string()],
                    redirect_uris: vec!["http://127.0.0.1:5000/cb".to_string()],
                    scope: "mcp:read".to_string(),
                    client_name: None,
                },
                redirect_uri: if bad_redir {
                    "not a valid url".to_string()
                } else {
                    "http://127.0.0.1:5000/cb".to_string()
                },
                code_challenge: compute_s256_challenge(
                    "synthetic_pkce_verifier_string_with_at_least_43_chars_abcdef0123",
                ),
                state: None,
                resource: "https://auth.example.test/mcp".to_string(),
                scopes: vec![Scope::try_new("mcp:read").unwrap()],
                cookie_hash: dara_mcp_oauth::hash_secret("good-cookie"),
            }))
        })
    }

    fn take_consent<'a>(
        &'a self,
        nonce_hash: &'a TokenHash,
    ) -> StoreFuture<'a, Result<Option<ConsentSession>, OAuthStoreError>> {
        if self.fail_get_consent || self.fail_take_consent_none {
            return Box::pin(async { Ok(None) });
        }
        self.get_consent(nonce_hash)
    }

    fn save_code<'a>(
        &'a self,
        _code_hash: &'a TokenHash,
        _record: AuthCodeRecord,
        _ttl_secs: i64,
    ) -> StoreFuture<'a, Result<(), OAuthStoreError>> {
        Box::pin(async { Err(OAuthStoreError::Backend("save_code boom".to_string())) })
    }

    fn consume_code<'a>(
        &'a self,
        _code_hash: &'a TokenHash,
    ) -> StoreFuture<'a, Result<Option<AuthCodeRecord>, OAuthStoreError>> {
        let wrong = self.wrong_client_or_resource_code;
        Box::pin(async move {
            Ok(Some(AuthCodeRecord {
                client_id: if wrong {
                    ClientId::from("other-client")
                } else {
                    ClientId::from("bad-store-client")
                },
                grant_id: GrantId::from("g-1"),
                subject: "owner".to_string(),
                resource: "https://auth.example.test/mcp".to_string(),
                scopes: vec![Scope::try_new("mcp:read").unwrap()],
                redirect_uri: "http://127.0.0.1:5000/cb".to_string(),
                code_challenge: compute_s256_challenge(
                    "synthetic_pkce_verifier_string_with_at_least_43_chars_abcdef0123",
                ),
                expires_at: unix_now() + 120,
            }))
        })
    }

    fn save_token_pair<'a>(
        &'a self,
        _access_hash: &'a TokenHash,
        _access: TokenRecord,
        _refresh_hash: &'a TokenHash,
        _refresh: TokenRecord,
    ) -> StoreFuture<'a, Result<(), OAuthStoreError>> {
        Box::pin(async { Err(OAuthStoreError::Backend("save_token_pair boom".to_string())) })
    }

    fn rotate_refresh<'a>(
        &'a self,
        _req: dara_mcp_oauth::store::RefreshRotationRequest<'a>,
    ) -> StoreFuture<'a, Result<RefreshOutcome, OAuthStoreError>> {
        Box::pin(async { Err(OAuthStoreError::Backend("rotate_refresh boom".to_string())) })
    }

    fn get_access_token<'a>(
        &'a self,
        _access_hash: &'a TokenHash,
    ) -> StoreFuture<'a, Result<Option<TokenRecord>, OAuthStoreError>> {
        Box::pin(async {
            Ok(Some(TokenRecord {
                client_id: ClientId::from("bad-store-client"),
                grant_id: GrantId::from("g-1"),
                subject: "owner".to_string(),
                resource: "https://wrong.example.test/mcp".to_string(),
                scopes: vec![Scope::try_new("mcp:read").unwrap()],
                expires_at: unix_now() + 120,
                consumed: false,
            }))
        })
    }

    fn revoke_by_token<'a>(
        &'a self,
        _client_id: &'a ClientId,
        _token_hash: &'a TokenHash,
    ) -> StoreFuture<'a, Result<bool, OAuthStoreError>> {
        Box::pin(async { Ok(false) })
    }
}

#[test]
fn config_crypto_and_write_guard_edge_cases() {
    assert_eq!(
        Scope::try_new("").err().unwrap(),
        OAuthConfigError::InvalidScope(String::new())
    );
    assert_eq!(
        Scope::try_new("bad scope").err().unwrap(),
        OAuthConfigError::InvalidScope("bad scope".to_string())
    );
    let s = Scope::try_new("mcp:read").unwrap();
    assert_eq!(s.to_string(), "mcp:read");

    assert!(matches!(
        McpOAuthConfig::try_new(
            "://bad",
            "https://auth.example.test/mcp",
            "Acme",
            vec![s.clone()]
        ),
        Err(OAuthConfigError::InvalidUrl {
            field: "issuer",
            ..
        })
    ));
    assert!(matches!(
        McpOAuthConfig::try_new(
            "ftp://auth.example.test",
            "https://auth.example.test/mcp",
            "Acme",
            vec![s.clone()]
        ),
        Err(OAuthConfigError::InvalidUrl {
            field: "issuer",
            ..
        })
    ));
    assert!(matches!(
        McpOAuthConfig::try_new(
            "https://auth.example.test",
            "://bad",
            "Acme",
            vec![s.clone()]
        ),
        Err(OAuthConfigError::InvalidUrl {
            field: "resource_url",
            ..
        })
    ));
    assert!(matches!(
        McpOAuthConfig::try_new(
            "https://auth.example.test",
            "ftp://auth.example.test/mcp",
            "Acme",
            vec![s.clone()]
        ),
        Err(OAuthConfigError::InvalidUrl {
            field: "resource_url",
            ..
        })
    ));
    assert_eq!(
        McpOAuthConfig::try_new(
            "https://auth.example.test",
            "https://auth.example.test/mcp",
            " ",
            vec![s.clone()]
        )
        .err()
        .unwrap(),
        OAuthConfigError::EmptyServiceName
    );
    assert_eq!(
        McpOAuthConfig::try_new(
            "https://auth.example.test",
            "https://auth.example.test/mcp",
            "Acme",
            vec![]
        )
        .err()
        .unwrap(),
        OAuthConfigError::EmptyScopes
    );

    let cfg = McpOAuthConfig::try_new(
        "http://127.0.0.1:8080",
        "http://127.0.0.1:8080",
        "Acme",
        vec![s.clone()],
    )
    .unwrap();
    assert_eq!(cfg.resource_path(), "/");
    assert_eq!(
        cfg.clone().with_consent_secret("   ").err().unwrap(),
        OAuthConfigError::EmptyConsentSecret
    );
    assert_eq!(
        cfg.clone().with_default_subject("   ").err().unwrap(),
        OAuthConfigError::EmptySubject
    );
    assert_eq!(
        cfg.clone().with_ttls(0, 60, 60).err().unwrap(),
        OAuthConfigError::InvalidTtl
    );

    let configured = cfg
        .with_consent_secret("synthetic-passphrase")
        .unwrap()
        .with_consent_cookie_name("custom_cookie")
        .with_ttls(60, 600, 3600)
        .unwrap();
    assert!(format!("{:?}", configured.consent_auth).contains("[REDACTED]"));
    assert!(format!("{:?}", ConsentAuth::ExternalMiddleware).contains("ExternalMiddleware"));
    assert_eq!(configured.parse_requested_scopes(None).unwrap().len(), 1);
    assert_eq!(
        configured
            .parse_requested_scopes(Some("mcp:read mcp:read"))
            .unwrap()
            .len(),
        1
    );
    assert!(configured.parse_requested_scopes(Some("unknown")).is_err());

    assert!(!verify_pkce_s256("short", "abc"));
    assert!(!verify_pkce_s256(&"!".repeat(43), "abc"));
    assert!(!is_valid_redirect_uri(""));
    assert!(!is_valid_redirect_uri("not a url"));
    assert!(!is_valid_redirect_uri("mailto:alice@example.com"));
    assert_eq!(
        escape_html("a&b<c>d\"e'f"),
        "a&amp;b&lt;c&gt;d&quot;e&#39;f"
    );

    // Newtype and enum invariants
    assert!(ClientId::try_new("   ").is_err());
    let cid = ClientId::try_new(" client-1 ").unwrap();
    assert_eq!(cid.as_str(), "client-1");
    assert_eq!(cid.as_ref(), "client-1");
    assert_eq!(cid.to_string(), "client-1");
    assert_eq!(ClientId::from("x".to_string()).as_str(), "x");
    let gid = GrantId::from("g".to_string());
    assert_eq!(gid.as_str(), "g");
    assert_eq!(gid.as_ref(), "g");
    assert_eq!(gid.to_string(), "g");
    let th = TokenHash::from_hex("abcd");
    assert_eq!(th.as_str(), "abcd");
    assert_eq!(th.as_ref(), "abcd");
    assert_eq!(th.to_string(), "abcd");
    let pass = SecretPassphrase::try_new("op-pass").unwrap();
    assert!(format!("{pass:?}").contains("[REDACTED]"));
    assert_eq!(ConsentDecision::Approve.as_str(), "approve");
    assert_eq!(ConsentDecision::Deny.as_str(), "deny");
    assert!("maybe".parse::<ConsentDecision>().is_err());
    assert!("implicit".parse::<GrantType>().is_err());
    assert_eq!(OAuthErrorCode::InvalidRequest.as_str(), "invalid_request");
    assert_eq!(
        OAuthErrorCode::InvalidRedirectUri.as_str(),
        "invalid_redirect_uri"
    );

    let _default_guard = WriteGuard::default();
}

#[tokio::test]
async fn store_eviction_expiration_and_principal_edge_cases() {
    let store = InMemoryOAuthStore::new();
    let scope = Scope::try_new("mcp:read").unwrap();

    // Eviction when max_clients is reached
    for idx in 0..3 {
        store
            .save_client(
                ClientRecord {
                    client_id: ClientId::from(format!("c-{idx}")),
                    client_id_issued_at: idx,
                    token_endpoint_auth_method: "none".to_string(),
                    grant_types: vec![],
                    response_types: vec![],
                    redirect_uris: vec![],
                    scope: "mcp:read".to_string(),
                    client_name: None,
                },
                60,
                2,
            )
            .await
            .unwrap();
    }
    assert!(store
        .get_client(&ClientId::from("c-0"))
        .await
        .unwrap()
        .is_none());

    // Save two consents and two auth codes so .retain(...) closures run inside save_consent/save_code
    let dummy_client = ClientRecord {
        client_id: ClientId::from("c-2"),
        client_id_issued_at: 2,
        token_endpoint_auth_method: "none".to_string(),
        grant_types: vec![],
        response_types: vec![],
        redirect_uris: vec![],
        scope: "mcp:read".to_string(),
        client_name: None,
    };
    for idx in 0..2 {
        store
            .save_consent(
                &TokenHash::from_hex(&format!("nh-{idx}")),
                ConsentSession {
                    client: dummy_client.clone(),
                    redirect_uri: "http://127.0.0.1/cb".to_string(),
                    code_challenge: "c".to_string(),
                    state: None,
                    resource: "https://auth.example.test/mcp".to_string(),
                    scopes: vec![scope.clone()],
                    cookie_hash: TokenHash::from_hex("ch"),
                },
                60,
            )
            .await
            .unwrap();
        store
            .save_code(
                &TokenHash::from_hex(&format!("cd-{idx}")),
                AuthCodeRecord {
                    client_id: ClientId::from("c-2"),
                    grant_id: GrantId::from("g-2"),
                    subject: "owner".to_string(),
                    resource: "https://auth.example.test/mcp".to_string(),
                    scopes: vec![scope.clone()],
                    redirect_uri: "http://127.0.0.1/cb".to_string(),
                    code_challenge: "c".to_string(),
                    expires_at: unix_now() + 60,
                },
                60,
            )
            .await
            .unwrap();
    }

    // Save expired & mismatched refresh tokens
    let past = unix_now() - 10;
    let future = unix_now() + 300;
    store
        .save_token_pair(
            &TokenHash::from_hex("acc-1"),
            TokenRecord {
                client_id: ClientId::from("c-1"),
                grant_id: GrantId::from("g-1"),
                subject: "owner".to_string(),
                resource: "https://auth.example.test/mcp".to_string(),
                scopes: vec![scope.clone()],
                expires_at: future,
                consumed: false,
            },
            &TokenHash::from_hex("ref-expired"),
            TokenRecord {
                client_id: ClientId::from("c-1"),
                grant_id: GrantId::from("g-1"),
                subject: "owner".to_string(),
                resource: "https://auth.example.test/mcp".to_string(),
                scopes: vec![scope.clone()],
                expires_at: past,
                consumed: false,
            },
        )
        .await
        .unwrap();
    store
        .save_token_pair(
            &TokenHash::from_hex("acc-2"),
            TokenRecord {
                client_id: ClientId::from("c-2"),
                grant_id: GrantId::from("g-2"),
                subject: "owner".to_string(),
                resource: "https://auth.example.test/mcp".to_string(),
                scopes: vec![scope.clone()],
                expires_at: future,
                consumed: false,
            },
            &TokenHash::from_hex("ref-valid"),
            TokenRecord {
                client_id: ClientId::from("c-2"),
                grant_id: GrantId::from("g-2"),
                subject: "owner".to_string(),
                resource: "https://auth.example.test/mcp".to_string(),
                scopes: vec![scope.clone()],
                expires_at: future,
                consumed: false,
            },
        )
        .await
        .unwrap();

    let h_missing = TokenHash::from_hex("missing");
    let h_exp = TokenHash::from_hex("ref-expired");
    let h_valid = TokenHash::from_hex("ref-valid");
    let h_na = TokenHash::from_hex("na");
    let h_nr = TokenHash::from_hex("nr");
    let cid_1 = ClientId::from("c-1");
    let cid_2 = ClientId::from("c-2");
    let cid_wrong = ClientId::from("wrong-client");

    assert_eq!(
        store
            .rotate_refresh(dara_mcp_oauth::RefreshRotationRequest {
                refresh_hash: &h_missing,
                expected_client_id: &cid_1,
                expected_resource: "https://auth.example.test/mcp",
                requested_scopes: None,
                new_access_hash: &h_na,
                access_ttl_secs: 60,
                new_refresh_hash: &h_nr,
                refresh_ttl_secs: 60,
            })
            .await
            .unwrap(),
        RefreshOutcome::NotFoundOrExpired
    );
    assert_eq!(
        store
            .rotate_refresh(dara_mcp_oauth::RefreshRotationRequest {
                refresh_hash: &h_exp,
                expected_client_id: &cid_1,
                expected_resource: "https://auth.example.test/mcp",
                requested_scopes: None,
                new_access_hash: &h_na,
                access_ttl_secs: 60,
                new_refresh_hash: &h_nr,
                refresh_ttl_secs: 60,
            })
            .await
            .unwrap(),
        RefreshOutcome::NotFoundOrExpired
    );
    assert_eq!(
        store
            .rotate_refresh(dara_mcp_oauth::RefreshRotationRequest {
                refresh_hash: &h_valid,
                expected_client_id: &cid_wrong,
                expected_resource: "https://auth.example.test/mcp",
                requested_scopes: None,
                new_access_hash: &h_na,
                access_ttl_secs: 60,
                new_refresh_hash: &h_nr,
                refresh_ttl_secs: 60,
            })
            .await
            .unwrap(),
        RefreshOutcome::Mismatch
    );
    assert_eq!(
        store
            .rotate_refresh(dara_mcp_oauth::RefreshRotationRequest {
                refresh_hash: &h_valid,
                expected_client_id: &cid_2,
                expected_resource: "https://auth.example.test/mcp",
                requested_scopes: Some(vec![Scope::try_new("mcp:write").unwrap()]),
                new_access_hash: &h_na,
                access_ttl_secs: 60,
                new_refresh_hash: &h_nr,
                refresh_ttl_secs: 60,
            })
            .await
            .unwrap(),
        RefreshOutcome::ScopeExceeded
    );

    // Revoke by refresh token & unknown token
    assert!(store.revoke_by_token(&cid_2, &h_valid).await.unwrap());
    assert!(!store
        .revoke_by_token(&cid_2, &TokenHash::from_hex("nonexistent"))
        .await
        .unwrap());
}

#[tokio::test]
async fn handlers_headers_and_principal_error_branches() {
    let cfg = McpOAuthConfig::try_new(
        "http://127.0.0.1:8080",
        "http://127.0.0.1:8080/mcp",
        "Acme HTTP",
        vec![Scope::try_new("mcp:read").unwrap()],
    )
    .unwrap()
    .with_consent_secret("pass")
    .unwrap();
    let state = Arc::new(McpOAuthState::try_new(cfg, Arc::new(InMemoryOAuthStore::new())).unwrap());
    let app = Router::new()
        .merge(oauth_router(state.clone()))
        .route(
            "/direct-mcp",
            get(|p: McpPrincipal| async move { p.client_id.to_string() }),
        )
        .layer(axum::middleware::from_fn(mcp_popup_headers))
        .with_state(state.clone());

    // OPTIONS preflight via mcp_popup_headers
    let opts = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::OPTIONS)
                .uri("/register")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(opts.status(), StatusCode::NO_CONTENT);

    // /register rejections
    let huge_body = vec![b'a'; 65 * 1024];
    assert_eq!(
        app.clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/register")
                    .body(Body::from(huge_body))
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
    for bad_reg in [
        "not json",
        r#"{"token_endpoint_auth_method":"client_secret_post","redirect_uris":["https://a.example.com/cb"]}"#,
        r#"{"redirect_uris":"not-array"}"#,
        r#"{"redirect_uris":[]}"#,
        r#"{"redirect_uris":["http://insecure.example.com/cb"]}"#,
    ] {
        assert_eq!(
            app.clone()
                .oneshot(
                    Request::builder()
                        .method(Method::POST)
                        .uri("/register")
                        .body(Body::from(bad_reg))
                        .unwrap()
                )
                .await
                .unwrap()
                .status(),
            StatusCode::BAD_REQUEST
        );
    }

    // Register a valid client for /authorize & /token negative checks
    let reg = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/register")
                .body(Body::from(
                    json!({"token_endpoint_auth_method": null, "redirect_uris": ["http://127.0.0.1:4000/cb"]}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let reg_json: serde_json::Value =
        serde_json::from_slice(&reg.into_body().collect().await.unwrap().to_bytes()).unwrap();
    let cid = reg_json["client_id"].as_str().unwrap();

    for bad_auth_qs in [
        "response_type=token".to_string(),
        "response_type=code".to_string(),
        "response_type=code&client_id=unknown".to_string(),
        format!("response_type=code&client_id={cid}"),
        format!("response_type=code&client_id={cid}&redirect_uri=https://evil.example.com/cb"),
        format!("response_type=code&client_id={cid}&redirect_uri=http://127.0.0.1:4000/cb&code_challenge_method=plain"),
        format!("response_type=code&client_id={cid}&redirect_uri=http://127.0.0.1:4000/cb&code_challenge_method=S256&code_challenge=short"),
        format!("response_type=code&client_id={cid}&redirect_uri=http://127.0.0.1:4000/cb&code_challenge_method=S256&code_challenge={}&resource=https://other.example.com", "a".repeat(43)),
        format!("response_type=code&client_id={cid}&redirect_uri=http://127.0.0.1:4000/cb&code_challenge_method=S256&code_challenge={}&scope=bad:scope", "a".repeat(43)),
    ] {
        assert_eq!(
            app.clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/authorize?{bad_auth_qs}"))
                        .body(Body::empty())
                        .unwrap()
                )
                .await
                .unwrap()
                .status(),
            StatusCode::BAD_REQUEST
        );
    }

    // HTTP issuer sets non-Secure cookie in /authorize
    let auth_ok = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/authorize?response_type=code&client_id={cid}&redirect_uri=http://127.0.0.1:4000/cb&code_challenge_method=S256&code_challenge={}",
                    "a".repeat(43)
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(auth_ok.status(), StatusCode::SEE_OTHER);
    let cookie_hdr = auth_ok
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(!cookie_hdr.contains("; Secure"));
    let loc = auth_ok
        .headers()
        .get(header::LOCATION)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let nonce = loc.split("request=").nth(1).unwrap().to_string();

    // /consent negative branches
    assert_eq!(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri("/consent?request=missing")
                    .body(Body::empty())
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri(&loc)
                    .header(header::COOKIE, "other=1; dara_mcp_consent=wrong")
                    .body(Body::empty())
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        app.clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/consent")
                    .body(Body::from(vec![b'x'; 17 * 1024]))
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
    let too_many_params = (0..35)
        .map(|i| format!("k{i}=v{i}"))
        .collect::<Vec<_>>()
        .join("&");
    assert_eq!(
        app.clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/consent")
                    .body(Body::from(too_many_params))
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
    assert_eq!(
        app.clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/consent")
                    .header(header::ORIGIN, "https://evil.example.com")
                    .body(Body::from("request=x"))
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        app.clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/consent")
                    .header(header::ORIGIN, "http://127.0.0.1:8080")
                    .body(Body::from("request=missing"))
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        app.clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/consent")
                    .header(header::ORIGIN, "http://127.0.0.1:8080")
                    .header(header::COOKIE, "dara_mcp_consent=wrong")
                    .body(Body::from(format!("request={nonce}")))
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    let valid_cookie = cookie_hdr.split(';').next().unwrap();
    assert_eq!(
        app.clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/consent")
                    .header(header::ORIGIN, "http://127.0.0.1:8080")
                    .header(header::COOKIE, valid_cookie)
                    .body(Body::from(format!(
                        "request={nonce}&decision=approve&secret=wrong"
                    )))
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    // Decision = deny redirects with error=access_denied
    let deny_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/consent")
                .header(header::ORIGIN, "http://127.0.0.1:8080")
                .header(header::COOKIE, valid_cookie)
                .body(Body::from(format!("request={nonce}&decision=deny")))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(deny_res.status(), StatusCode::SEE_OTHER);
    assert!(deny_res
        .headers()
        .get(header::LOCATION)
        .unwrap()
        .to_str()
        .unwrap()
        .contains("error=access_denied"));

    // /token negative branches
    for bad_tok_body in [
        "grant_type=authorization_code".to_string(),
        format!(
            "grant_type=authorization_code&client_id={cid}&resource=https://wrong.example.test"
        ),
        format!("grant_type=client_credentials&client_id={cid}"),
        format!("grant_type=authorization_code&client_id={cid}"),
        format!("grant_type=authorization_code&client_id={cid}&code=missing"),
        format!("grant_type=refresh_token&client_id={cid}"),
        format!("grant_type=refresh_token&client_id={cid}&refresh_token=r&scope=bad:scope"),
        format!("grant_type=refresh_token&client_id={cid}&refresh_token=missing"),
    ] {
        assert_eq!(
            app.clone()
                .oneshot(
                    Request::builder()
                        .method(Method::POST)
                        .uri("/token")
                        .body(Body::from(bad_tok_body))
                        .unwrap()
                )
                .await
                .unwrap()
                .status(),
            StatusCode::BAD_REQUEST
        );
    }

    // /revoke with oversized body & non-matching token
    assert_eq!(
        app.clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/revoke")
                    .body(Body::from(vec![b'z'; 17 * 1024]))
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
    assert_eq!(
        app.clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/revoke")
                    .body(Body::from(format!("client_id={cid}&token=unknown")))
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );

    // Direct McpPrincipal FromRequestParts rejections (no header, dup header, basic, oversized token)
    for bad_hdrs in [
        vec![],
        vec![("authorization", "Basic abc")],
        vec![("authorization", "Bearer   ")],
        vec![("authorization", "Bearer a"), ("authorization", "Bearer b")],
    ] {
        let mut builder = Request::builder().uri("/direct-mcp");
        for (k, v) in bad_hdrs {
            builder = builder.header(k, v);
        }
        assert_eq!(
            app.clone()
                .oneshot(builder.body(Body::empty()).unwrap())
                .await
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );
    }

    // FailingStore exercises 500 server_error branches & mismatched resource/redirect/PKCE
    let fail_cfg = McpOAuthConfig::try_new(
        "https://auth.example.test",
        "https://auth.example.test/mcp",
        "Acme Failing",
        vec![Scope::try_new("mcp:read").unwrap()],
    )
    .unwrap()
    .with_external_consent_auth();

    let fail_app = oauth_router(Arc::new(
        McpOAuthState::try_new(fail_cfg.clone(), Arc::new(FailingStore::default())).unwrap(),
    ));
    assert_eq!(
        fail_app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/register")
                    .body(Body::from(
                        r#"{"redirect_uris":["http://127.0.0.1:5000/cb"]}"#
                    ))
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert_eq!(
        fail_app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/authorize?response_type=code&client_id=bad-store-client&redirect_uri=http://127.0.0.1:5000/cb&code_challenge_method=S256&code_challenge={}",
                        "a".repeat(43)
                    ))
                    .body(Body::empty())
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert_eq!(
        fail_app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/consent")
                    .header(header::ORIGIN, "https://auth.example.test")
                    .header(header::COOKIE, "dara_mcp_consent=good-cookie")
                    .body(Body::from("request=n&decision=approve"))
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    // Token exchange against FailingStore: mismatched redirect_uri, wrong verifier, save_token_pair 500, rotate_refresh 500
    assert_eq!(
        fail_app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/token")
                    .body(Body::from("grant_type=authorization_code&client_id=bad-store-client&code=c&redirect_uri=http://127.0.0.1:5000/other&code_verifier=x"))
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        fail_app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/token")
                    .body(Body::from("grant_type=authorization_code&client_id=bad-store-client&code=c&redirect_uri=http://127.0.0.1:5000/cb&code_verifier=wrong"))
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        fail_app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/token")
                    .body(Body::from("grant_type=authorization_code&client_id=bad-store-client&code=c&redirect_uri=http://127.0.0.1:5000/cb&code_verifier=synthetic_pkce_verifier_string_with_at_least_43_chars_abcdef0123"))
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert_eq!(
        fail_app
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/token")
                    .body(Body::from(
                        "grant_type=refresh_token&client_id=bad-store-client&refresh_token=r"
                    ))
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );

    // Additional FailingStore variants: bad redirect URI in consent, take_consent None, wrong client code, wrong audience token
    let none_take_app = oauth_router(Arc::new(
        McpOAuthState::try_new(
            fail_cfg.clone(),
            Arc::new(FailingStore {
                fail_take_consent_none: true,
                ..Default::default()
            }),
        )
        .unwrap(),
    ));
    assert_eq!(
        none_take_app
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/consent")
                    .header(header::ORIGIN, "https://auth.example.test")
                    .header(header::COOKIE, "dara_mcp_consent=good-cookie")
                    .body(Body::from("request=n&decision=approve"))
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );

    let bad_redir_app = oauth_router(Arc::new(
        McpOAuthState::try_new(
            fail_cfg.clone(),
            Arc::new(FailingStore {
                bad_redirect_in_consent: true,
                ..Default::default()
            }),
        )
        .unwrap(),
    ));
    assert_eq!(
        bad_redir_app
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/consent")
                    .header(header::ORIGIN, "https://auth.example.test")
                    .header(header::COOKIE, "dara_mcp_consent=good-cookie")
                    .body(Body::from("request=n&decision=approve"))
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );

    let wrong_client_state = Arc::new(
        McpOAuthState::try_new(
            fail_cfg,
            Arc::new(FailingStore {
                wrong_client_or_resource_code: true,
                ..Default::default()
            }),
        )
        .unwrap(),
    );
    let wrong_client_app = Router::new()
        .merge(oauth_router(wrong_client_state.clone()))
        .route(
            "/direct-mcp",
            get(|p: McpPrincipal| async move { p.client_id.to_string() }),
        )
        .with_state(wrong_client_state);
    assert_eq!(
        wrong_client_app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/token")
                    .body(Body::from(
                        "grant_type=authorization_code&client_id=bad-store-client&code=c"
                    ))
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        wrong_client_app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/direct-mcp")
                    .header(header::AUTHORIZATION, "Bearer tok")
                    .body(Body::empty())
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );

    // Extra branch coverage: ConsentAuth::ExternalMiddleware Debug, unmatched Cookie,
    // >512-char Bearer, invalid form UTF-8, /revoke empty token, consumed consent, scope-exceeded refresh
    assert_eq!(
        format!("{:?}", ConsentAuth::ExternalMiddleware),
        "ConsentAuth::ExternalMiddleware"
    );
    let long_bearer = format!("Bearer {}", "a".repeat(600));
    assert_eq!(
        wrong_client_app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/direct-mcp")
                    .header(header::AUTHORIZATION, long_bearer)
                    .body(Body::empty())
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        wrong_client_app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/token")
                    .body(Body::from(
                        "grant_type=refresh_token&client_id=unknown-client"
                    ))
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        wrong_client_app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/token")
                    .body(Body::from("x=".to_string() + &"a".repeat(17_000)))
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
    assert_eq!(
        wrong_client_app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/revoke")
                    .body(Body::from("x=".to_string() + &"a".repeat(17_000)))
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
    assert_eq!(
        wrong_client_app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/revoke")
                    .body(Body::from("client_id=c1&token="))
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        wrong_client_app
            .oneshot(
                Request::builder()
                    .uri("/consent?request=missing")
                    .header(header::COOKIE, "unrelated=val")
                    .body(Body::empty())
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );

    // Real in-memory flow for consumed consent, ScopeExceeded on refresh, and requested_scopes = None
    let mem_cfg = McpOAuthConfig::try_new(
        "https://auth.example.test",
        "https://auth.example.test/mcp",
        "Acme MCP",
        vec![
            Scope::try_new("mcp:read").unwrap(),
            Scope::try_new("mcp:write").unwrap(),
        ],
    )
    .unwrap()
    .with_external_consent_auth();
    let mem_store = Arc::new(InMemoryOAuthStore::new());
    let mem_state = Arc::new(McpOAuthState::try_new(mem_cfg, mem_store.clone()).unwrap());
    let mem_app = oauth_router(mem_state);

    let dcr = mem_app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/register")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "redirect_uris": ["https://client.example.com/cb"],
                        "client_name": "Acme"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let dcr_json: serde_json::Value =
        serde_json::from_slice(&dcr.into_body().collect().await.unwrap().to_bytes()).unwrap();
    let cid = dcr_json["client_id"].as_str().unwrap().to_string();
    let verifier = "v".repeat(48);
    let challenge = compute_s256_challenge(&verifier);
    let auth_res = mem_app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/authorize?response_type=code&client_id={cid}&redirect_uri=https://client.example.com/cb&code_challenge={challenge}&code_challenge_method=S256&scope=mcp:read"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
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
    let nonce = auth_res
        .headers()
        .get(header::LOCATION)
        .unwrap()
        .to_str()
        .unwrap()
        .split("request=")
        .nth(1)
        .unwrap()
        .to_string();

    let approve_res = mem_app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/consent")
                .header(header::ORIGIN, "https://auth.example.test")
                .header(header::COOKIE, cookie.clone())
                .body(Body::from(format!("request={nonce}&decision=approve")))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(approve_res.status(), StatusCode::SEE_OTHER);
    let redir_loc = approve_res
        .headers()
        .get(header::LOCATION)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let code = redir_loc.split("code=").nth(1).unwrap().to_string();

    // Second POST with same nonce -> None in take_consent -> 400 invalid_grant
    assert_eq!(
        mem_app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/consent")
                    .header(header::ORIGIN, "https://auth.example.test")
                    .header(header::COOKIE, cookie)
                    .body(Body::from(format!("request={nonce}&decision=approve")))
                    .unwrap(),
            )
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );

    // Exchange code -> get refresh_token -> ask for ungranted mcp:write scope -> 400 invalid_scope
    let tok_res = mem_app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/token")
                .body(Body::from(format!(
                    "grant_type=authorization_code&client_id={cid}&code={code}&redirect_uri=https://client.example.com/cb&code_verifier={verifier}"
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    let tok_json: serde_json::Value =
        serde_json::from_slice(&tok_res.into_body().collect().await.unwrap().to_bytes()).unwrap();
    let refresh_tok = tok_json["refresh_token"].as_str().unwrap().to_string();
    assert_eq!(
        mem_app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/token")
                    .body(Body::from(format!(
                        "grant_type=refresh_token&client_id={cid}&refresh_token={refresh_tok}&scope=mcp:write"
                    )))
                    .unwrap(),
            )
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    // Refresh with no scope parameter (requested_scopes = None)
    assert_eq!(
        mem_app
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/token")
                    .body(Body::from(format!(
                        "grant_type=refresh_token&client_id={cid}&refresh_token={refresh_tok}"
                    )))
                    .unwrap(),
            )
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );

    let _unused: HashMap<String, String> = HashMap::new();
}

#[tokio::test]
async fn pkce_verifier_accepts_dash_underscore_and_principal_rejects_non_utf8_auth() {
    let verifier = "Abcd_Efgh-Ijkl_Mnop-Qrst_Uvwx-Yz01_2345-6789";
    let challenge = compute_s256_challenge(verifier);
    assert!(verify_pkce_s256(verifier, &challenge));
    assert!(dara_mcp_oauth::is_valid_s256_challenge(
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-_z"
    ));
    assert!(!dara_mcp_oauth::is_valid_s256_challenge(
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa+_z"
    ));

    let cfg = McpOAuthConfig::try_new(
        "https://auth.example.test",
        "https://auth.example.test/mcp",
        "Acme MCP",
        vec![Scope::try_new("mcp:read").unwrap()],
    )
    .unwrap()
    .with_external_consent_auth();
    let state = Arc::new(McpOAuthState::try_new(cfg, Arc::new(InMemoryOAuthStore::new())).unwrap());
    let app = Router::new()
        .route(
            "/protected",
            get(|_: McpPrincipal| async { StatusCode::OK }),
        )
        .with_state(state);
    let non_utf8 = axum::http::HeaderValue::from_bytes(b"\xff").unwrap();
    let res = app
        .oneshot(
            Request::builder()
                .uri("/protected")
                .header(header::AUTHORIZATION, non_utf8)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn require_mcp_auth_allows_options_and_keyed_write_guard_isolates_quotas() {
    let cfg = McpOAuthConfig::try_new(
        "https://auth.example.test",
        "https://auth.example.test/mcp",
        "Acme MCP",
        vec![Scope::try_new("mcp:read").unwrap()],
    )
    .unwrap()
    .with_external_consent_auth();
    let state = Arc::new(McpOAuthState::try_new(cfg, Arc::new(InMemoryOAuthStore::new())).unwrap());
    let app = Router::new()
        .route(
            "/mcp",
            axum::routing::any(|| async { StatusCode::NO_CONTENT }),
        )
        .layer(axum::middleware::from_fn_with_state(
            state,
            require_mcp_auth,
        ));
    let opt_res = app
        .oneshot(
            Request::builder()
                .method(Method::OPTIONS)
                .uri("/mcp")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(opt_res.status(), StatusCode::NO_CONTENT);

    let default_guard = KeyedWriteGuard::default();
    let now = std::time::Instant::now();
    assert!(default_guard
        .check_and_record("default-user", "ok", true, now)
        .is_ok());

    let guard = KeyedWriteGuard::new(WriteGuardConfig {
        max_operations: 1,
        window: std::time::Duration::from_secs(60),
        max_chars: 64,
    })
    .with_max_tracked_keys(2);

    assert!(guard.check_and_record("alice", "op1", true, now).is_ok());
    assert_eq!(
        guard.check_and_record("alice", "op2", true, now),
        Err(WriteGuardError::RateLimited {
            max_operations: 1,
            window_secs: 60,
        })
    );
    // Independent quota for bob
    assert!(guard.check_and_record("bob", "op1", true, now).is_ok());
    assert_eq!(guard.tracked_keys(), 2);

    // At capacity with active keys -> fail closed for carol
    assert!(matches!(
        guard.check_and_record("carol", "op1", true, now),
        Err(WriteGuardError::RateLimited { .. })
    ));

    // After window elapses, expired idle buckets are evicted so carol succeeds
    let expired = now + std::time::Duration::from_secs(61);
    assert!(guard
        .check_and_record("carol", "op1", true, expired)
        .is_ok());
    assert_eq!(guard.tracked_keys(), 1);
}
