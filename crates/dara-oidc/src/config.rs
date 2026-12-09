//! OIDC endpoint presets, configuration, user identity, and error types.

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use jsonwebtoken::Algorithm;
use serde::{Deserialize, Serialize};
use serde_json::json;
use thiserror::Error;

/// Authorization, token, and JWKS endpoints for an OIDC provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OidcEndpoints {
    pub authorization_url: String,
    pub token_url: String,
    pub jwks_url: String,
}

impl OidcEndpoints {
    /// Standard Google OpenID Connect endpoints.
    #[must_use]
    pub fn google() -> Self {
        Self {
            authorization_url: "https://accounts.google.com/o/oauth2/v2/auth".to_string(),
            token_url: "https://oauth2.googleapis.com/token".to_string(),
            jwks_url: "https://www.googleapis.com/oauth2/v3/certs".to_string(),
        }
    }

    /// Custom OIDC endpoints (useful for self-hosted IdPs or `wiremock` tests).
    #[must_use]
    pub fn custom(
        authorization_url: impl Into<String>,
        token_url: impl Into<String>,
        jwks_url: impl Into<String>,
    ) -> Self {
        Self {
            authorization_url: authorization_url.into(),
            token_url: token_url.into(),
            jwks_url: jwks_url.into(),
        }
    }
}

impl Default for OidcEndpoints {
    fn default() -> Self {
        Self::google()
    }
}

/// Verified end-user profile extracted from an OIDC `id_token` and stored in the session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OidcUser {
    pub sub: String,
    pub email: String,
    pub email_verified: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
}

/// Configuration for the OIDC relying party and signed session cookies.
#[derive(Clone)]
pub struct OidcConfig {
    pub client_id: String,
    pub client_secret: String,
    pub issuer: String,
    pub redirect_uri: String,
    pub post_login_redirect: String,
    pub endpoints: OidcEndpoints,
    pub scopes: Vec<String>,
    pub session_secret: Vec<u8>,
    pub state_cookie_name: String,
    pub session_cookie_name: String,
    pub cookie_secure: bool,
    pub state_ttl_secs: i64,
    pub session_ttl_secs: i64,
    pub require_verified_email: bool,
    pub allowed_id_token_algs: Vec<Algorithm>,
}

impl std::fmt::Debug for OidcConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OidcConfig")
            .field("client_id", &self.client_id)
            .field("issuer", &self.issuer)
            .field("redirect_uri", &self.redirect_uri)
            .field("endpoints", &self.endpoints)
            .finish_non_exhaustive()
    }
}

impl OidcConfig {
    /// Construct an [`OidcConfig`] with secure defaults (`RS256`/`ES256`/`EdDSA`, `HttpOnly`, `SameSite=Lax`).
    #[must_use]
    pub fn new(
        client_id: impl Into<String>,
        client_secret: impl Into<String>,
        issuer: impl Into<String>,
        redirect_uri: impl Into<String>,
        session_secret: &[u8],
        endpoints: OidcEndpoints,
    ) -> Self {
        let redirect = redirect_uri.into();
        let secure = redirect.starts_with("https://");
        Self {
            client_id: client_id.into(),
            client_secret: client_secret.into(),
            issuer: issuer.into(),
            redirect_uri: redirect,
            post_login_redirect: "/".to_string(),
            endpoints,
            scopes: vec![
                "openid".to_string(),
                "email".to_string(),
                "profile".to_string(),
            ],
            session_secret: session_secret.to_vec(),
            state_cookie_name: "dara_oidc_state".to_string(),
            session_cookie_name: "dara_oidc_session".to_string(),
            cookie_secure: secure,
            state_ttl_secs: 600,
            session_ttl_secs: 7 * 24 * 3600,
            require_verified_email: true,
            allowed_id_token_algs: vec![Algorithm::RS256, Algorithm::ES256, Algorithm::EdDSA],
        }
    }

    /// Set the URL to redirect browsers to after a successful `/auth/callback`.
    #[must_use]
    pub fn with_post_login_redirect(mut self, path_or_url: impl Into<String>) -> Self {
        self.post_login_redirect = path_or_url.into();
        self
    }

    /// Override allowed `id_token` JWS algorithms (for example enabling `Algorithm::HS256` in `wiremock` tests).
    #[must_use]
    pub fn with_allowed_id_token_algorithms(mut self, algs: Vec<Algorithm>) -> Self {
        self.allowed_id_token_algs = algs;
        self
    }
}

/// Errors produced during OIDC configuration, token exchange, or session verification.
#[derive(Debug, Error)]
pub enum OidcError {
    #[error("session signing secret must be at least 32 bytes")]
    WeakSessionSecret,
    #[error("invalid OIDC URL: {0}")]
    InvalidUrl(String),
    #[error("HTTP client failure: {0}")]
    Http(String),
    #[error("authentication required")]
    Unauthorized,
    #[error("invalid OAuth state or PKCE callback: {0}")]
    InvalidCallback(&'static str),
    #[error("identity token verification failed: {0}")]
    InvalidIdToken(&'static str),
}

impl IntoResponse for OidcError {
    fn into_response(self) -> Response {
        let (status, code) = match &self {
            Self::WeakSessionSecret | Self::InvalidUrl(_) | Self::Http(_) => {
                (StatusCode::INTERNAL_SERVER_ERROR, "oidc_internal_error")
            }
            Self::Unauthorized => (StatusCode::UNAUTHORIZED, "unauthorized"),
            Self::InvalidCallback(_) => (StatusCode::BAD_REQUEST, "invalid_oidc_callback"),
            Self::InvalidIdToken(_) => (StatusCode::UNAUTHORIZED, "invalid_id_token"),
        };
        (
            status,
            Json(json!({
                "error": code,
                "message": self.to_string(),
            })),
        )
            .into_response()
    }
}
