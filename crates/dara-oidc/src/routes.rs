//! Axum routes for `/auth/login`, `/auth/callback`, `/auth/logout`, and `/auth/me`.

use std::{collections::HashMap, sync::Arc, time::Duration};

use axum::{
    extract::{Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use url::Url;

use crate::{
    config::{OidcConfig, OidcError},
    cookies::{
        build_cookie_header, ct_eq, pkce_s256_challenge, random_token, random_token_with,
        read_cookie, SessionManager,
    },
    extractors::CurrentUser,
    jwks::JwksVerifier,
};

type RngFillFn = Arc<dyn Fn(&mut [u8]) -> Result<(), String> + Send + Sync>;

/// Shared Axum state for [`oidc_router`] and [`crate::oidc_session_middleware`].
pub struct OidcState {
    pub config: OidcConfig,
    pub sessions: SessionManager,
    pub jwks: JwksVerifier,
    pub http: reqwest::Client,
    rng: Option<RngFillFn>,
}

impl OidcState {
    /// Validate `config` and construct an [`OidcState`].
    pub fn try_new(config: OidcConfig) -> Result<Self, OidcError> {
        let sessions = SessionManager::try_new(&config.session_secret)?;
        reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .build()
            .map(|http| {
                let jwks = JwksVerifier::new(http.clone());
                Self {
                    config,
                    sessions,
                    jwks,
                    http,
                    rng: None,
                }
            })
            .map_err(OidcError::from)
    }

    /// Override the random byte source used for CSRF `state`, `nonce`, and PKCE verifiers.
    #[must_use]
    pub fn with_rng<F>(mut self, rng: F) -> Self
    where
        F: Fn(&mut [u8]) -> Result<(), String> + Send + Sync + 'static,
    {
        self.rng = Some(Arc::new(rng));
        self
    }

    fn next_token(&self) -> Result<String, OidcError> {
        match &self.rng {
            Some(rng) => random_token_with(|buf| rng(buf)),
            None => random_token(),
        }
    }
}

/// Mount `/auth/login`, `/auth/callback`, `/auth/logout`, and `/auth/me`.
pub fn oidc_router<S>(state: Arc<OidcState>) -> Router<S> {
    Router::new()
        .route("/auth/login", get(login_start))
        .route("/auth/callback", get(login_callback))
        .route("/auth/logout", post(logout_post))
        .route("/auth/me", get(me_get))
        .with_state(state)
}

async fn login_start(State(state): State<Arc<OidcState>>) -> Result<Response, OidcError> {
    let csrf_state = state.next_token()?;
    let nonce = state.next_token()?;
    let pkce_verifier = state.next_token()?;
    let challenge = pkce_s256_challenge(&pkce_verifier);

    let mut auth_url = Url::parse(&state.config.endpoints.authorization_url)
        .map_err(|e| OidcError::InvalidUrl(e.to_string()))?;
    auth_url
        .query_pairs_mut()
        .append_pair("client_id", state.config.client_id.as_str())
        .append_pair("redirect_uri", &state.config.redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", &state.config.scopes.join(" "))
        .append_pair("state", &csrf_state)
        .append_pair("nonce", &nonce)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256");

    state
        .sessions
        .sign_attempt(
            &csrf_state,
            &nonce,
            &pkce_verifier,
            state.config.state_ttl_secs,
        )
        .and_then(|attempt_jwt| {
            build_cookie_header(
                &state.config,
                &state.config.state_cookie_name,
                &attempt_jwt,
                state.config.state_ttl_secs,
                "/",
            )
        })
        .map(|cookie| {
            let mut res = Redirect::to(auth_url.as_str()).into_response();
            res.headers_mut().append(header::SET_COOKIE, cookie);
            res
        })
}

#[derive(Debug, Deserialize)]
struct TokenEndpointResponse {
    id_token: String,
}

async fn login_callback(
    State(state): State<Arc<OidcState>>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, OidcError> {
    if query.contains_key("error") {
        return Err(OidcError::InvalidCallback("provider returned an error"));
    }
    let Some(code) = query.get("code").filter(|s| !s.is_empty()) else {
        return Err(OidcError::InvalidCallback("missing authorization code"));
    };
    let Some(returned_state) = query.get("state").filter(|s| !s.is_empty()) else {
        return Err(OidcError::InvalidCallback("missing state parameter"));
    };
    let Some(raw_cookie) = read_cookie(&headers, &state.config.state_cookie_name) else {
        return Err(OidcError::InvalidCallback("missing state cookie"));
    };

    let attempt = state.sessions.verify_attempt(raw_cookie)?;
    if !ct_eq(&attempt.state, returned_state) {
        return Err(OidcError::InvalidCallback("CSRF state mismatch"));
    }

    let token_resp: TokenEndpointResponse = state
        .http
        .post(&state.config.endpoints.token_url)
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("client_id", state.config.client_id.as_str()),
            ("client_secret", state.config.client_secret.as_str()),
            ("redirect_uri", state.config.redirect_uri.as_str()),
            ("code_verifier", attempt.pkce_verifier.as_str()),
        ])
        .send()
        .await?
        .error_for_status()
        .map_err(|_| OidcError::Unauthorized)?
        .json()
        .await?;

    let user = state
        .jwks
        .verify_id_token(&state.config, &token_resp.id_token, &attempt.nonce)
        .await?;
    state
        .sessions
        .issue_session(&user, state.config.session_ttl_secs)
        .and_then(|session_jwt| {
            let session_cookie = build_cookie_header(
                &state.config,
                &state.config.session_cookie_name,
                &session_jwt,
                state.config.session_ttl_secs,
                "/",
            )?;
            build_cookie_header(&state.config, &state.config.state_cookie_name, "", 0, "/").map(
                |clear_state_cookie| {
                    let mut res = Redirect::to(&state.config.post_login_redirect).into_response();
                    res.headers_mut().append(header::SET_COOKIE, session_cookie);
                    res.headers_mut()
                        .append(header::SET_COOKIE, clear_state_cookie);
                    res
                },
            )
        })
}

async fn logout_post(State(state): State<Arc<OidcState>>) -> Result<Response, OidcError> {
    let clear = build_cookie_header(&state.config, &state.config.session_cookie_name, "", 0, "/")?;
    let mut res = StatusCode::NO_CONTENT.into_response();
    res.headers_mut().append(header::SET_COOKIE, clear);
    Ok(res)
}

async fn me_get(CurrentUser(user): CurrentUser) -> Json<crate::config::OidcUser> {
    Json(user)
}
