//! Axum HTTP handlers and router for Remote MCP OAuth 2.1 endpoints.

use std::{collections::HashMap, sync::Arc};

use axum::{
    extract::{Query, State},
    http::{header, Extensions, HeaderMap, HeaderValue, StatusCode},
    middleware,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use bytes::Bytes;
use serde_json::{json, Value};
use url::Url;

use crate::{
    config::{
        ClientId, ConsentAuth, ConsentDecision, ConsentSubject, GrantId, GrantType, McpOAuthConfig,
        OAuthConfigError, OAuthErrorCode, Scope,
    },
    crypto::{
        escape_html, generate_opaque_token, hash_secret, is_valid_redirect_uri,
        is_valid_s256_challenge, secrets_equal, unix_timestamp_secs, verify_pkce_s256,
    },
    headers::mcp_popup_headers,
    store::{
        AuthCodeRecord, ClientRecord, ConsentSession, OAuthStore, RefreshOutcome,
        RefreshRotationRequest, TokenRecord,
    },
};

/// Shared Axum state holding [`McpOAuthConfig`] and an [`OAuthStore`].
#[derive(Clone)]
pub struct McpOAuthState {
    pub config: McpOAuthConfig,
    pub store: Arc<dyn OAuthStore>,
}

impl McpOAuthState {
    /// Validate that consent protection is configured and construct [`McpOAuthState`].
    pub fn try_new(
        config: McpOAuthConfig,
        store: Arc<dyn OAuthStore>,
    ) -> Result<Self, OAuthConfigError> {
        if config.consent_auth.is_none() {
            return Err(OAuthConfigError::MissingConsentAuth);
        }
        Ok(Self { config, store })
    }

    /// Construct [`McpOAuthState`] directly.
    ///
    /// Note: if `config.consent_auth` is `None`, `/consent` endpoints fail closed
    /// with `500 Internal Server Error`. Prefer [`McpOAuthState::try_new`].
    #[must_use]
    pub fn new(config: McpOAuthConfig, store: Arc<dyn OAuthStore>) -> Self {
        Self { config, store }
    }
}

/// Build the complete Remote MCP OAuth 2.1 Axum [`Router`].
pub fn oauth_router<S>(state: Arc<McpOAuthState>) -> Router<S> {
    Router::new()
        .route(
            "/.well-known/oauth-protected-resource",
            get(protected_resource_metadata),
        )
        .route(
            "/.well-known/oauth-protected-resource/{*subpath}",
            get(protected_resource_metadata),
        )
        .route(
            "/.well-known/oauth-authorization-server",
            get(authorization_server_metadata),
        )
        .route(
            "/.well-known/oauth-authorization-server/{*subpath}",
            get(authorization_server_metadata),
        )
        .route(
            "/.well-known/openid-configuration",
            get(authorization_server_metadata),
        )
        .route("/register", post(register_client))
        .route("/authorize", get(authorize_get))
        .route("/consent", get(consent_get).post(consent_post))
        .route("/token", post(token_post))
        .route("/revoke", post(revoke_post))
        .layer(middleware::from_fn(mcp_popup_headers))
        .with_state(state)
}

fn oauth_err(status: StatusCode, code: OAuthErrorCode, desc: &str) -> Response {
    (
        status,
        Json(json!({ "error": code.as_str(), "error_description": desc })),
    )
        .into_response()
}

fn parse_form(body: &[u8]) -> Result<HashMap<String, String>, Response> {
    if body.len() > 16 * 1024 {
        return Err(oauth_err(
            StatusCode::PAYLOAD_TOO_LARGE,
            OAuthErrorCode::InvalidRequest,
            "Form body exceeds 16 KiB limit",
        ));
    }
    let mut map = HashMap::new();
    for (idx, (k, v)) in url::form_urlencoded::parse(body).enumerate() {
        if idx >= 32 {
            return Err(oauth_err(
                StatusCode::PAYLOAD_TOO_LARGE,
                OAuthErrorCode::InvalidRequest,
                "Too many form parameters",
            ));
        }
        map.insert(k.into_owned(), v.into_owned());
    }
    Ok(map)
}

fn extract_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let prefix = format!("{name}=");
    for text in headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
    {
        for part in text.split(';') {
            if let Some(val) = part.trim().strip_prefix(&prefix) {
                return Some(val.to_string());
            }
        }
    }
    None
}

async fn protected_resource_metadata(State(state): State<Arc<McpOAuthState>>) -> Json<Value> {
    let scopes: Vec<&str> = state
        .config
        .supported_scopes
        .iter()
        .map(Scope::as_str)
        .collect();
    Json(json!({
        "resource": state.config.resource_url.as_str(),
        "authorization_servers": [state.config.issuer_base()],
        "scopes_supported": scopes,
        "bearer_methods_supported": ["header"],
        "resource_name": state.config.service_name,
    }))
}

async fn authorization_server_metadata(State(state): State<Arc<McpOAuthState>>) -> Json<Value> {
    let base = state.config.issuer_base();
    let scopes: Vec<&str> = state
        .config
        .supported_scopes
        .iter()
        .map(Scope::as_str)
        .collect();
    Json(json!({
        "issuer": base,
        "authorization_endpoint": format!("{base}/authorize"),
        "token_endpoint": format!("{base}/token"),
        "registration_endpoint": format!("{base}/register"),
        "revocation_endpoint": format!("{base}/revoke"),
        "response_types_supported": ["code"],
        "grant_types_supported": [
            GrantType::AuthorizationCode.as_str(),
            GrantType::RefreshToken.as_str(),
        ],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["none"],
        "revocation_endpoint_auth_methods_supported": ["none"],
        "scopes_supported": scopes,
    }))
}

async fn register_client(State(state): State<Arc<McpOAuthState>>, body: Bytes) -> Response {
    if body.len() > 64 * 1024 {
        return oauth_err(
            StatusCode::PAYLOAD_TOO_LARGE,
            OAuthErrorCode::InvalidRequest,
            "Payload too large",
        );
    }
    let Ok(meta) = serde_json::from_slice::<Value>(&body) else {
        return oauth_err(
            StatusCode::BAD_REQUEST,
            OAuthErrorCode::InvalidRequest,
            "Invalid JSON",
        );
    };
    let auth_method = match meta.get("token_endpoint_auth_method") {
        None | Some(Value::Null) => "none",
        Some(v) => v.as_str().unwrap_or(""),
    };
    if auth_method != "none" {
        return oauth_err(
            StatusCode::BAD_REQUEST,
            OAuthErrorCode::InvalidClientMetadata,
            "Only public PKCE clients (token_endpoint_auth_method=none) are supported",
        );
    }

    let Some(uris) = meta.get("redirect_uris").and_then(Value::as_array) else {
        return oauth_err(
            StatusCode::BAD_REQUEST,
            OAuthErrorCode::InvalidClientMetadata,
            "redirect_uris array is required",
        );
    };
    if uris.is_empty() || uris.len() > 10 {
        return oauth_err(
            StatusCode::BAD_REQUEST,
            OAuthErrorCode::InvalidClientMetadata,
            "Provide between 1 and 10 redirect_uris",
        );
    }
    let mut redirect_uris = Vec::with_capacity(uris.len());
    for item in uris {
        let Some(uri) = item.as_str().filter(|s| is_valid_redirect_uri(s)) else {
            return oauth_err(
                StatusCode::BAD_REQUEST,
                OAuthErrorCode::InvalidClientMetadata,
                "Redirect URIs must use HTTPS or loopback HTTP without fragments or credentials",
            );
        };
        redirect_uris.push(uri.to_string());
    }

    let scope_str = state
        .config
        .supported_scopes
        .iter()
        .map(Scope::as_str)
        .collect::<Vec<_>>()
        .join(" ");
    let client_name = meta
        .get("client_name")
        .and_then(Value::as_str)
        .map(|s| s.trim().chars().take(120).collect::<String>())
        .filter(|s| !s.is_empty());

    let client = ClientRecord {
        client_id: ClientId::generate(),
        client_id_issued_at: unix_timestamp_secs(),
        token_endpoint_auth_method: "none".to_string(),
        grant_types: vec![
            GrantType::AuthorizationCode.as_str().to_string(),
            GrantType::RefreshToken.as_str().to_string(),
        ],
        response_types: vec!["code".to_string()],
        redirect_uris,
        scope: scope_str,
        client_name,
    };

    if state
        .store
        .save_client(
            client.clone(),
            state.config.client_ttl_secs,
            state.config.max_registered_clients,
        )
        .await
        .is_err()
    {
        return oauth_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            OAuthErrorCode::ServerError,
            "Failed to store client registration",
        );
    }

    (StatusCode::CREATED, Json(client)).into_response()
}

async fn authorize_get(
    State(state): State<Arc<McpOAuthState>>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    if q.get("response_type").map(String::as_str) != Some("code") {
        return oauth_err(
            StatusCode::BAD_REQUEST,
            OAuthErrorCode::UnsupportedResponseType,
            "response_type must be code",
        );
    }
    let Ok(client_id) = ClientId::try_new(q.get("client_id").map(String::as_str).unwrap_or(""))
    else {
        return oauth_err(
            StatusCode::BAD_REQUEST,
            OAuthErrorCode::InvalidRequest,
            "Missing client_id",
        );
    };
    let Ok(Some(client)) = state.store.get_client(&client_id).await else {
        return oauth_err(
            StatusCode::BAD_REQUEST,
            OAuthErrorCode::InvalidClient,
            "Unknown client_id",
        );
    };
    let Some(redirect_uri) = q.get("redirect_uri") else {
        return oauth_err(
            StatusCode::BAD_REQUEST,
            OAuthErrorCode::InvalidRequest,
            "Missing redirect_uri",
        );
    };
    if !client.redirect_uris.iter().any(|u| u == redirect_uri) {
        return oauth_err(
            StatusCode::BAD_REQUEST,
            OAuthErrorCode::InvalidRequest,
            "Unregistered redirect_uri",
        );
    }
    if q.get("code_challenge_method").map(String::as_str) != Some("S256") {
        return oauth_err(
            StatusCode::BAD_REQUEST,
            OAuthErrorCode::InvalidRequest,
            "code_challenge_method must be S256",
        );
    }
    let challenge = q.get("code_challenge").map(String::as_str).unwrap_or("");
    if !is_valid_s256_challenge(challenge) {
        return oauth_err(
            StatusCode::BAD_REQUEST,
            OAuthErrorCode::InvalidRequest,
            "Invalid PKCE S256 code_challenge",
        );
    }
    if !matches_resource(
        &state.config.resource_url,
        q.get("resource").map(String::as_str),
    ) {
        return oauth_err(
            StatusCode::BAD_REQUEST,
            OAuthErrorCode::InvalidTarget,
            "Requested resource does not match server resource URL",
        );
    }
    let Ok(scopes) = state
        .config
        .parse_requested_scopes(q.get("scope").map(String::as_str))
    else {
        return oauth_err(
            StatusCode::BAD_REQUEST,
            OAuthErrorCode::InvalidScope,
            "Unsupported scope requested",
        );
    };

    let nonce = generate_opaque_token();
    let csrf_cookie = generate_opaque_token();
    let session = ConsentSession {
        client,
        redirect_uri: redirect_uri.clone(),
        code_challenge: challenge.to_string(),
        state: q.get("state").cloned(),
        resource: state.config.resource_url.to_string(),
        scopes,
        cookie_hash: hash_secret(&csrf_cookie),
    };
    if state
        .store
        .save_consent(&hash_secret(&nonce), session, state.config.consent_ttl_secs)
        .await
        .is_err()
    {
        return oauth_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            OAuthErrorCode::ServerError,
            "Failed to persist consent session",
        );
    }

    let secure = if state.config.issuer.scheme() == "https" {
        "; Secure"
    } else {
        ""
    };
    let cookie = format!(
        "{}={csrf_cookie}; HttpOnly; SameSite=Lax; Path=/consent; Max-Age={}{secure}",
        state.config.consent_cookie_name, state.config.consent_ttl_secs
    );
    let encoded: String = url::form_urlencoded::byte_serialize(nonce.as_bytes()).collect();
    let location = format!("/consent?request={encoded}");

    let mut headers = HeaderMap::new();
    headers.extend(
        HeaderValue::from_str(&cookie)
            .ok()
            .map(|v| (header::SET_COOKIE, v)),
    );
    headers.extend(
        HeaderValue::from_str(&location)
            .ok()
            .map(|v| (header::LOCATION, v)),
    );
    (StatusCode::SEE_OTHER, headers).into_response()
}

async fn consent_get(
    State(state): State<Arc<McpOAuthState>>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let Some(ref consent_auth) = state.config.consent_auth else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Consent protection is not configured.",
        )
            .into_response();
    };
    let nonce = q.get("request").map(String::as_str).unwrap_or("");
    let Ok(Some(session)) = state.store.get_consent(&hash_secret(nonce)).await else {
        return (
            StatusCode::BAD_REQUEST,
            "Consent session is invalid or expired.",
        )
            .into_response();
    };
    let cookie_ok = extract_cookie(&headers, &state.config.consent_cookie_name)
        .is_some_and(|c| secrets_equal(hash_secret(&c).as_str(), session.cookie_hash.as_str()));
    if !cookie_ok {
        return (
            StatusCode::BAD_REQUEST,
            "Consent cookie mismatch or expired.",
        )
            .into_response();
    }

    let client_label = session
        .client
        .client_name
        .as_deref()
        .unwrap_or(session.client.client_id.as_str());
    let scopes_label = session
        .scopes
        .iter()
        .map(Scope::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    let secret_field = match consent_auth {
        ConsentAuth::Secret(_) => {
            "<label>Operator secret <input type=\"password\" name=\"secret\" required autocomplete=\"current-password\" maxlength=\"512\"></label>"
        }
        ConsentAuth::ExternalMiddleware => "",
    };
    let html = format!(
        "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>{title} — MCP Authorization</title><style>body{{font:16px/1.5 system-ui,sans-serif;max-width:38rem;margin:3rem auto;padding:1rem}}code{{word-break:break-all}}input,button{{font:inherit;padding:.55rem .9rem;margin:.4rem .3rem .4rem 0}}input{{width:95%}}</style><h1>Authorize {title}</h1><p>Client: <strong>{client}</strong></p><p>Scopes: <code>{scopes}</code></p><p>Redirect URI: <code>{redirect}</code></p><form method=\"post\" action=\"/consent\"><input type=\"hidden\" name=\"request\" value=\"{nonce}\">{secret_field}<div><button type=\"submit\" name=\"decision\" value=\"approve\">Approve</button><button type=\"submit\" name=\"decision\" value=\"deny\" formnovalidate>Deny</button></div></form></html>",
        title = escape_html(&state.config.service_name),
        client = escape_html(client_label),
        scopes = escape_html(&scopes_label),
        redirect = escape_html(&session.redirect_uri),
        nonce = escape_html(nonce),
    );

    let mut resp_headers = HeaderMap::new();
    resp_headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    (StatusCode::OK, resp_headers, html).into_response()
}

async fn consent_post(
    State(state): State<Arc<McpOAuthState>>,
    headers: HeaderMap,
    extensions: Extensions,
    body: Bytes,
) -> Response {
    let Some(ref consent_auth) = state.config.consent_auth else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Consent protection is not configured.",
        )
            .into_response();
    };
    let form = match parse_form(&body) {
        Ok(f) => f,
        Err(res) => return res,
    };
    let expected_origin = state.config.issuer.origin().ascii_serialization();
    let origin = headers
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if origin != expected_origin {
        return (StatusCode::FORBIDDEN, "Invalid Origin header").into_response();
    }

    let nonce = form.get("request").map(String::as_str).unwrap_or("");
    let nonce_hash = hash_secret(nonce);
    let Ok(Some(session)) = state.store.get_consent(&nonce_hash).await else {
        return (
            StatusCode::BAD_REQUEST,
            "Consent session is invalid or expired.",
        )
            .into_response();
    };
    let cookie_ok = extract_cookie(&headers, &state.config.consent_cookie_name)
        .is_some_and(|c| secrets_equal(hash_secret(&c).as_str(), session.cookie_hash.as_str()));
    if !cookie_ok {
        return (StatusCode::BAD_REQUEST, "Consent cookie mismatch.").into_response();
    }

    let Ok(decision) = form
        .get("decision")
        .map(String::as_str)
        .unwrap_or("")
        .parse::<ConsentDecision>()
    else {
        return (StatusCode::BAD_REQUEST, "Invalid consent decision.").into_response();
    };

    if decision == ConsentDecision::Approve {
        if let ConsentAuth::Secret(ref required_secret) = consent_auth {
            let provided = form.get("secret").map(String::as_str).unwrap_or("");
            if !secrets_equal(provided, required_secret.as_str()) {
                return (StatusCode::FORBIDDEN, "Invalid operator secret.").into_response();
            }
        }
    }

    let Ok(Some(session)) = state.store.take_consent(&nonce_hash).await else {
        return oauth_err(
            StatusCode::BAD_REQUEST,
            OAuthErrorCode::InvalidGrant,
            "Consent already consumed or expired",
        );
    };
    let Ok(mut redirect) = Url::parse(&session.redirect_uri) else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "Invalid redirect URI").into_response();
    };
    if let Some(ref st) = session.state {
        redirect.query_pairs_mut().append_pair("state", st);
    }

    match decision {
        ConsentDecision::Deny => {
            redirect
                .query_pairs_mut()
                .append_pair("error", OAuthErrorCode::AccessDenied.as_str());
        }
        ConsentDecision::Approve => {
            let code = generate_opaque_token();
            let subject = extensions
                .get::<ConsentSubject>()
                .map(|s| s.0.trim())
                .filter(|s| !s.is_empty())
                .map_or_else(|| state.config.default_subject.clone(), ToOwned::to_owned);
            let record = AuthCodeRecord {
                client_id: session.client.client_id,
                grant_id: GrantId::generate(),
                subject,
                resource: session.resource,
                scopes: session.scopes,
                redirect_uri: session.redirect_uri,
                code_challenge: session.code_challenge,
                expires_at: unix_timestamp_secs().saturating_add(state.config.code_ttl_secs),
            };
            if state
                .store
                .save_code(&hash_secret(&code), record, state.config.code_ttl_secs)
                .await
                .is_err()
            {
                return (StatusCode::INTERNAL_SERVER_ERROR, "Failed to issue code").into_response();
            }
            redirect.query_pairs_mut().append_pair("code", &code);
        }
    }

    let clear_cookie = format!(
        "{}=; HttpOnly; SameSite=Lax; Path=/consent; Max-Age=0",
        state.config.consent_cookie_name
    );
    let mut resp_headers = HeaderMap::new();
    resp_headers.extend(
        HeaderValue::from_str(&clear_cookie)
            .ok()
            .map(|v| (header::SET_COOKIE, v)),
    );
    resp_headers.extend(
        HeaderValue::from_str(redirect.as_str())
            .ok()
            .map(|v| (header::LOCATION, v)),
    );
    (StatusCode::SEE_OTHER, resp_headers).into_response()
}

async fn token_post(State(state): State<Arc<McpOAuthState>>, body: Bytes) -> Response {
    let form = match parse_form(&body) {
        Ok(f) => f,
        Err(res) => return res,
    };
    let Ok(client_id) = ClientId::try_new(form.get("client_id").map(String::as_str).unwrap_or(""))
    else {
        return oauth_err(
            StatusCode::BAD_REQUEST,
            OAuthErrorCode::InvalidClient,
            "Invalid client_id",
        );
    };
    if !matches!(state.store.get_client(&client_id).await, Ok(Some(_))) {
        return oauth_err(
            StatusCode::BAD_REQUEST,
            OAuthErrorCode::InvalidClient,
            "Invalid client_id",
        );
    }
    if !matches_resource(
        &state.config.resource_url,
        form.get("resource").map(String::as_str),
    ) {
        return oauth_err(
            StatusCode::BAD_REQUEST,
            OAuthErrorCode::InvalidTarget,
            "Invalid resource parameter",
        );
    }

    match form
        .get("grant_type")
        .map(String::as_str)
        .unwrap_or("")
        .parse::<GrantType>()
    {
        Ok(GrantType::AuthorizationCode) => exchange_code(&state, &client_id, &form).await,
        Ok(GrantType::RefreshToken) => exchange_refresh(&state, &client_id, &form).await,
        Err(_) => oauth_err(
            StatusCode::BAD_REQUEST,
            OAuthErrorCode::UnsupportedGrantType,
            "Supported grant_types: authorization_code, refresh_token",
        ),
    }
}

async fn exchange_code(
    state: &McpOAuthState,
    client_id: &ClientId,
    form: &HashMap<String, String>,
) -> Response {
    let Some(raw_code) = form.get("code").filter(|s| !s.is_empty()) else {
        return oauth_err(
            StatusCode::BAD_REQUEST,
            OAuthErrorCode::InvalidRequest,
            "Missing code",
        );
    };
    let Ok(Some(code_rec)) = state.store.consume_code(&hash_secret(raw_code)).await else {
        return oauth_err(
            StatusCode::BAD_REQUEST,
            OAuthErrorCode::InvalidGrant,
            "Authorization code is invalid, expired, or already used",
        );
    };
    if &code_rec.client_id != client_id || code_rec.resource != state.config.resource_url.as_str() {
        return oauth_err(
            StatusCode::BAD_REQUEST,
            OAuthErrorCode::InvalidGrant,
            "Grant mismatch",
        );
    }
    if form.get("redirect_uri").map(String::as_str) != Some(code_rec.redirect_uri.as_str()) {
        return oauth_err(
            StatusCode::BAD_REQUEST,
            OAuthErrorCode::InvalidGrant,
            "redirect_uri does not match authorization request",
        );
    }
    let verifier = form.get("code_verifier").map(String::as_str).unwrap_or("");
    if !verify_pkce_s256(verifier, &code_rec.code_challenge) {
        return oauth_err(
            StatusCode::BAD_REQUEST,
            OAuthErrorCode::InvalidGrant,
            "PKCE S256 verification failed",
        );
    }

    let now = unix_timestamp_secs();
    let access_raw = generate_opaque_token();
    let refresh_raw = generate_opaque_token();
    let access_rec = TokenRecord {
        client_id: client_id.clone(),
        grant_id: code_rec.grant_id.clone(),
        subject: code_rec.subject.clone(),
        resource: code_rec.resource.clone(),
        scopes: code_rec.scopes.clone(),
        expires_at: now.saturating_add(state.config.access_ttl_secs),
        consumed: false,
    };
    let refresh_rec = TokenRecord {
        client_id: client_id.clone(),
        grant_id: code_rec.grant_id,
        subject: code_rec.subject,
        resource: code_rec.resource,
        scopes: code_rec.scopes.clone(),
        expires_at: now.saturating_add(state.config.refresh_ttl_secs),
        consumed: false,
    };

    if state
        .store
        .save_token_pair(
            &hash_secret(&access_raw),
            access_rec,
            &hash_secret(&refresh_raw),
            refresh_rec,
        )
        .await
        .is_err()
    {
        return oauth_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            OAuthErrorCode::ServerError,
            "Failed to persist tokens",
        );
    }

    token_success_json(
        &access_raw,
        &refresh_raw,
        state.config.access_ttl_secs,
        &code_rec.scopes,
    )
}

async fn exchange_refresh(
    state: &McpOAuthState,
    client_id: &ClientId,
    form: &HashMap<String, String>,
) -> Response {
    let Some(raw_refresh) = form.get("refresh_token").filter(|s| !s.is_empty()) else {
        return oauth_err(
            StatusCode::BAD_REQUEST,
            OAuthErrorCode::InvalidRequest,
            "Missing refresh_token",
        );
    };
    let requested_scopes = match form.get("scope").filter(|s| !s.trim().is_empty()) {
        Some(raw) => match state.config.parse_requested_scopes(Some(raw)) {
            Ok(s) => Some(s),
            Err(_) => {
                return oauth_err(
                    StatusCode::BAD_REQUEST,
                    OAuthErrorCode::InvalidScope,
                    "Requested scope is unsupported",
                );
            }
        },
        None => None,
    };

    let access_raw = generate_opaque_token();
    let refresh_raw = generate_opaque_token();
    let outcome = state
        .store
        .rotate_refresh(RefreshRotationRequest {
            refresh_hash: &hash_secret(raw_refresh),
            expected_client_id: client_id,
            expected_resource: state.config.resource_url.as_str(),
            requested_scopes,
            new_access_hash: &hash_secret(&access_raw),
            access_ttl_secs: state.config.access_ttl_secs,
            new_refresh_hash: &hash_secret(&refresh_raw),
            refresh_ttl_secs: state.config.refresh_ttl_secs,
        })
        .await;

    match outcome {
        Ok(RefreshOutcome::Rotated(scopes)) => token_success_json(
            &access_raw,
            &refresh_raw,
            state.config.access_ttl_secs,
            &scopes,
        ),
        Ok(RefreshOutcome::ReplayDetected) => oauth_err(
            StatusCode::BAD_REQUEST,
            OAuthErrorCode::InvalidGrant,
            "Refresh token reuse detected; grant lineage revoked",
        ),
        Ok(RefreshOutcome::ScopeExceeded) => oauth_err(
            StatusCode::BAD_REQUEST,
            OAuthErrorCode::InvalidScope,
            "Requested scope exceeds granted permissions",
        ),
        Ok(RefreshOutcome::NotFoundOrExpired | RefreshOutcome::Mismatch) => oauth_err(
            StatusCode::BAD_REQUEST,
            OAuthErrorCode::InvalidGrant,
            "Invalid or expired refresh_token",
        ),
        Err(_) => oauth_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            OAuthErrorCode::ServerError,
            "Token rotation failed",
        ),
    }
}

fn token_success_json(access: &str, refresh: &str, expires_in: i64, scopes: &[Scope]) -> Response {
    let scope_str = scopes
        .iter()
        .map(Scope::as_str)
        .collect::<Vec<_>>()
        .join(" ");
    (
        StatusCode::OK,
        Json(json!({
            "access_token": access,
            "token_type": "Bearer",
            "expires_in": expires_in,
            "refresh_token": refresh,
            "scope": scope_str,
        })),
    )
        .into_response()
}

async fn revoke_post(State(state): State<Arc<McpOAuthState>>, body: Bytes) -> Response {
    let form = match parse_form(&body) {
        Ok(f) => f,
        Err(res) => return res,
    };
    let raw_client = form.get("client_id").map(String::as_str).unwrap_or("");
    let raw_token = form.get("token").map(String::as_str).unwrap_or("");
    if let (Ok(client_id), Some(tok)) = (
        ClientId::try_new(raw_client),
        Some(raw_token).filter(|s| !s.is_empty()),
    ) {
        let _ = state
            .store
            .revoke_by_token(&client_id, &hash_secret(tok))
            .await;
    }
    (StatusCode::OK, Json(json!({}))).into_response()
}

fn matches_resource(expected: &Url, raw: Option<&str>) -> bool {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => true,
        Some(val) => Url::parse(val).is_ok_and(|u| u.as_str() == expected.as_str()),
    }
}
