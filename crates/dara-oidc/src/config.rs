//! OIDC endpoint presets, configuration, user identity, and error types.

use std::fmt;

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey};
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

/// OIDC client identifier registered with the identity provider (`#[serde(transparent)]`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct OidcClientId(String);

impl OidcClientId {
    /// Borrow the client identifier string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for OidcClientId {
    fn from(s: &str) -> Self {
        Self(s.to_string())
    }
}

impl From<String> for OidcClientId {
    fn from(s: String) -> Self {
        Self(s)
    }
}

impl AsRef<str> for OidcClientId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for OidcClientId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Stable OIDC user subject identifier (`sub` claim, `#[serde(transparent)]`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SubjectId(String);

impl SubjectId {
    /// Borrow the subject identifier slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for SubjectId {
    fn from(s: &str) -> Self {
        Self(s.to_string())
    }
}

impl From<String> for SubjectId {
    fn from(s: String) -> Self {
        Self(s)
    }
}

impl AsRef<str> for SubjectId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SubjectId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// OIDC relying-party client secret with redacted [`fmt::Debug`].
#[derive(Clone, PartialEq, Eq)]
pub struct ClientSecret(String);

impl ClientSecret {
    /// Borrow the underlying secret string for token exchange requests.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for ClientSecret {
    fn from(s: &str) -> Self {
        Self(s.to_string())
    }
}

impl From<String> for ClientSecret {
    fn from(s: String) -> Self {
        Self(s)
    }
}

impl fmt::Debug for ClientSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ClientSecret([REDACTED])")
    }
}

/// Validated HS256 session-cookie signing secret (`>= 32` bytes) with redacted [`fmt::Debug`].
#[derive(Clone)]
pub struct SessionSecret {
    bytes: Vec<u8>,
    encoding_key: EncodingKey,
    decoding_key: DecodingKey,
}

impl PartialEq for SessionSecret {
    fn eq(&self, other: &Self) -> bool {
        self.bytes == other.bytes
    }
}

impl Eq for SessionSecret {}

impl SessionSecret {
    /// Validate that `bytes` has at least 32 bytes of signing entropy.
    pub fn try_new(bytes: &[u8]) -> Result<Self, OidcError> {
        let (encoding_key, decoding_key) = match (
            EncodingKey::from_secret(bytes),
            DecodingKey::from_secret(bytes),
        ) {
            (Ok(enc), Ok(dec)) => (enc, dec),
            _ => return Err(OidcError::WeakSessionSecret),
        };
        if bytes.len() < 32 {
            return Err(OidcError::WeakSessionSecret);
        }
        Ok(Self {
            bytes: bytes.to_vec(),
            encoding_key,
            decoding_key,
        })
    }

    /// Borrow the secret signing bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub(crate) fn encoding_key(&self) -> &EncodingKey {
        &self.encoding_key
    }

    pub(crate) fn decoding_key(&self) -> &DecodingKey {
        &self.decoding_key
    }
}

impl fmt::Debug for SessionSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SessionSecret([REDACTED])")
    }
}

/// `SameSite` policy attribute applied to OIDC state and session cookies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CookieSameSite {
    #[default]
    Lax,
    Strict,
    None,
}

impl CookieSameSite {
    /// Header attribute token for `Set-Cookie`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Lax => "Lax",
            Self::Strict => "Strict",
            Self::None => "None",
        }
    }
}

/// Signed JWT cookie kind preventing cross-substitution between login attempts and sessions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TokenKind {
    OidcAttempt,
    OidcSession,
}

/// Verified end-user profile extracted from an OIDC `id_token` and stored in the session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OidcUser {
    pub sub: SubjectId,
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
    pub client_id: OidcClientId,
    pub client_secret: ClientSecret,
    pub issuer: String,
    pub redirect_uri: String,
    pub post_login_redirect: String,
    pub endpoints: OidcEndpoints,
    pub scopes: Vec<String>,
    pub session_secret: Vec<u8>,
    pub state_cookie_name: String,
    pub session_cookie_name: String,
    pub cookie_secure: bool,
    pub cookie_same_site: CookieSameSite,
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
        client_id: impl Into<OidcClientId>,
        client_secret: impl Into<ClientSecret>,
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
            cookie_same_site: CookieSameSite::Lax,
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
    #[error("system random number generator failed: {0}")]
    Rng(String),
    #[error("JWT signing error: {0}")]
    Jwt(#[from] jsonwebtoken::errors::Error),
}

impl From<reqwest::Error> for OidcError {
    fn from(err: reqwest::Error) -> Self {
        Self::Http(err.to_string())
    }
}

impl IntoResponse for OidcError {
    fn into_response(self) -> Response {
        let (status, code) = match &self {
            Self::WeakSessionSecret
            | Self::InvalidUrl(_)
            | Self::Http(_)
            | Self::Rng(_)
            | Self::Jwt(_) => (StatusCode::INTERNAL_SERVER_ERROR, "oidc_internal_error"),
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
