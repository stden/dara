//! Parameterized configuration and scope types for Remote MCP OAuth 2.1.

use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use url::Url;
use uuid::Uuid;

/// Errors returned when constructing [`Scope`] or [`McpOAuthConfig`].
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum OAuthConfigError {
    #[error("invalid URL for {field}: {reason}")]
    InvalidUrl { field: &'static str, reason: String },
    #[error("invalid OAuth scope '{0}'")]
    InvalidScope(String),
    #[error("invalid OAuth value: {0}")]
    InvalidValue(&'static str),
    #[error("at least one supported scope must be configured")]
    EmptyScopes,
    #[error("service_name cannot be empty")]
    EmptyServiceName,
    #[error("TTL values must be positive")]
    InvalidTtl,
    #[error("consent passphrase cannot be empty")]
    EmptyConsentSecret,
    #[error("default subject cannot be empty")]
    EmptySubject,
    #[error("consent protection must be configured via with_consent_secret or with_external_consent_auth")]
    MissingConsentAuth,
}

/// Registered OAuth client identifier (`#[serde(transparent)]`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ClientId(String);

impl ClientId {
    /// Generate a fresh random UUID v4 [`ClientId`].
    #[must_use]
    pub fn generate() -> Self {
        Self(Uuid::new_v4().to_string())
    }

    /// Construct a validated non-empty [`ClientId`].
    pub fn try_new(raw: &str) -> Result<Self, OAuthConfigError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(OAuthConfigError::InvalidValue("client_id"));
        }
        Ok(Self(trimmed.to_string()))
    }

    /// Borrow the underlying string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for ClientId {
    fn from(s: &str) -> Self {
        Self(s.to_string())
    }
}

impl From<String> for ClientId {
    fn from(s: String) -> Self {
        Self(s)
    }
}

impl AsRef<str> for ClientId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ClientId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Token lineage identifier linking authorization codes, access tokens, and rotated refresh tokens.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct GrantId(String);

impl GrantId {
    /// Generate a fresh UUID v4 [`GrantId`].
    #[must_use]
    pub fn generate() -> Self {
        Self(Uuid::new_v4().to_string())
    }

    /// Borrow the underlying grant identifier.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for GrantId {
    fn from(s: &str) -> Self {
        Self(s.to_string())
    }
}

impl From<String> for GrantId {
    fn from(s: String) -> Self {
        Self(s)
    }
}

impl AsRef<str> for GrantId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for GrantId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// SHA-256 hex digest of a bearer token, refresh token, authorization code, or CSRF secret.
///
/// Distinct from raw secret strings at compile time so unhashed credentials cannot be
/// passed into storage lookups or persisted accidentally.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TokenHash(String);

impl TokenHash {
    /// Construct a [`TokenHash`] from a known digest string (used for persistence/testing).
    #[must_use]
    pub fn from_hex(digest: &str) -> Self {
        Self(digest.to_string())
    }

    /// Borrow the lowercase hex digest.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for TokenHash {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for TokenHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Validated non-empty operator passphrase for built-in `/consent` authentication.
///
/// Redacts its inner value in [`fmt::Debug`].
#[derive(Clone, PartialEq, Eq)]
pub struct SecretPassphrase(String);

impl SecretPassphrase {
    /// Validate and construct a non-empty [`SecretPassphrase`].
    pub fn try_new(raw: &str) -> Result<Self, OAuthConfigError> {
        if raw.trim().is_empty() {
            return Err(OAuthConfigError::EmptyConsentSecret);
        }
        Ok(Self(raw.to_string()))
    }

    /// Borrow the secret passphrase slice for constant-time comparison.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretPassphrase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretPassphrase([REDACTED])")
    }
}

/// Fail-closed consent decision submitted on `POST /consent`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsentDecision {
    Approve,
    Deny,
}

impl ConsentDecision {
    /// Returns the wire form parameter value (`"approve"` or `"deny"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Approve => "approve",
            Self::Deny => "deny",
        }
    }
}

impl FromStr for ConsentDecision {
    type Err = OAuthConfigError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "approve" => Ok(Self::Approve),
            "deny" => Ok(Self::Deny),
            _ => Err(OAuthConfigError::InvalidValue("decision")),
        }
    }
}

/// OAuth 2.1 grant types supported at `/token`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GrantType {
    AuthorizationCode,
    RefreshToken,
}

impl GrantType {
    /// Static OAuth 2.1 `grant_type` wire identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AuthorizationCode => "authorization_code",
            Self::RefreshToken => "refresh_token",
        }
    }
}

impl FromStr for GrantType {
    type Err = OAuthConfigError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "authorization_code" => Ok(Self::AuthorizationCode),
            "refresh_token" => Ok(Self::RefreshToken),
            _ => Err(OAuthConfigError::InvalidValue("grant_type")),
        }
    }
}

/// Standard RFC 6749 / RFC 6750 / RFC 8707 OAuth 2.1 error codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OAuthErrorCode {
    InvalidRequest,
    InvalidClient,
    InvalidGrant,
    InvalidScope,
    InvalidTarget,
    UnsupportedGrantType,
    UnsupportedResponseType,
    InvalidRedirectUri,
    InvalidClientMetadata,
    ServerError,
    AccessDenied,
    InvalidToken,
    InsufficientScope,
}

impl OAuthErrorCode {
    /// Static wire error identifier string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidRequest => "invalid_request",
            Self::InvalidClient => "invalid_client",
            Self::InvalidGrant => "invalid_grant",
            Self::InvalidScope => "invalid_scope",
            Self::InvalidTarget => "invalid_target",
            Self::UnsupportedGrantType => "unsupported_grant_type",
            Self::UnsupportedResponseType => "unsupported_response_type",
            Self::InvalidRedirectUri => "invalid_redirect_uri",
            Self::InvalidClientMetadata => "invalid_client_metadata",
            Self::ServerError => "server_error",
            Self::AccessDenied => "access_denied",
            Self::InvalidToken => "invalid_token",
            Self::InsufficientScope => "insufficient_scope",
        }
    }
}

/// Validated RFC 6749 OAuth 2.0 scope token (`%x21 / %x23-5B / %x5D-7E`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Scope(String);

impl Scope {
    /// Validate and construct an OAuth [`Scope`].
    pub fn try_new(raw: impl Into<String>) -> Result<Self, OAuthConfigError> {
        let value = raw.into();
        if value.is_empty() || value.len() > 128 {
            return Err(OAuthConfigError::InvalidScope(value));
        }
        let valid = value
            .bytes()
            .all(|b| b == 0x21 || (0x23..=0x5B).contains(&b) || (0x5D..=0x7E).contains(&b));
        if !valid {
            return Err(OAuthConfigError::InvalidScope(value));
        }
        Ok(Self(value))
    }

    /// Borrow the scope string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for Scope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Server-verified authenticated operator identity inserted into request extensions
/// by upstream auth middleware before `/consent` executes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsentSubject(pub String);

/// Authentication strategy protecting `GET/POST /consent`.
///
/// Defaults to unconfigured (`None`), which fails closed with `500` or
/// [`OAuthConfigError::MissingConsentAuth`] until either [`McpOAuthConfig::with_consent_secret`]
/// or [`McpOAuthConfig::with_external_consent_auth`] is explicitly selected.
#[derive(Clone, PartialEq, Eq)]
pub enum ConsentAuth {
    /// Built-in HTML password field verified in constant time on `POST /consent`.
    Secret(SecretPassphrase),
    /// Opt-in mode where upstream Axum middleware (for example OIDC session auth)
    /// protects `/consent` and optionally inserts [`ConsentSubject`].
    ExternalMiddleware,
}

impl std::fmt::Debug for ConsentAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Secret(_) => f.write_str("ConsentAuth::Secret([REDACTED])"),
            Self::ExternalMiddleware => f.write_str("ConsentAuth::ExternalMiddleware"),
        }
    }
}

/// Fully parameterized Remote MCP OAuth 2.1 configuration.
#[derive(Debug, Clone)]
pub struct McpOAuthConfig {
    /// Authorization server issuer origin (for example `https://auth.example.test`).
    pub issuer: Url,
    /// Canonical protected MCP resource URL (for example `https://auth.example.test/mcp`).
    pub resource_url: Url,
    /// Human-readable service title shown in metadata and on `/consent`.
    pub service_name: String,
    /// Supported OAuth scopes advertised in discovery metadata.
    pub supported_scopes: Vec<Scope>,
    /// Consent protection mode (`Secret` or `ExternalMiddleware`). Fails closed when `None`.
    pub consent_auth: Option<ConsentAuth>,
    /// Subject identifier recorded on issued grants when no [`ConsentSubject`] extension is present.
    pub default_subject: String,
    /// Cookie name used to bind `/authorize` -> `/consent` against CSRF.
    pub consent_cookie_name: String,
    /// Authorization code lifetime in seconds (default `120`).
    pub code_ttl_secs: i64,
    /// Access token lifetime in seconds (default `900`).
    pub access_ttl_secs: i64,
    /// Refresh token lifetime in seconds (default `2_592_000` / 30 days).
    pub refresh_ttl_secs: i64,
    /// Pending consent request lifetime in seconds (default `600`).
    pub consent_ttl_secs: i64,
    /// Dynamic client registration lifetime in seconds (default `31_536_000` / 365 days).
    pub client_ttl_secs: i64,
    /// Maximum registered dynamic clients kept in memory before idle eviction.
    pub max_registered_clients: usize,
}

impl McpOAuthConfig {
    /// Validate and construct an [`McpOAuthConfig`].
    pub fn try_new(
        issuer: &str,
        resource_url: &str,
        service_name: impl Into<String>,
        supported_scopes: Vec<Scope>,
    ) -> Result<Self, OAuthConfigError> {
        Self::try_new_inner(issuer, resource_url, service_name.into(), supported_scopes)
    }

    fn try_new_inner(
        issuer: &str,
        resource_url: &str,
        service_name: String,
        supported_scopes: Vec<Scope>,
    ) -> Result<Self, OAuthConfigError> {
        let issuer_url = Url::parse(issuer).map_err(|err| OAuthConfigError::InvalidUrl {
            field: "issuer",
            reason: err.to_string(),
        })?;
        if !matches!(issuer_url.scheme(), "https" | "http") || issuer_url.host_str().is_none() {
            return Err(OAuthConfigError::InvalidUrl {
                field: "issuer",
                reason: "must be an HTTP or HTTPS URL with a host".to_string(),
            });
        }

        let res_url = Url::parse(resource_url).map_err(|err| OAuthConfigError::InvalidUrl {
            field: "resource_url",
            reason: err.to_string(),
        })?;
        if !matches!(res_url.scheme(), "https" | "http") || res_url.host_str().is_none() {
            return Err(OAuthConfigError::InvalidUrl {
                field: "resource_url",
                reason: "must be an HTTP or HTTPS URL with a host".to_string(),
            });
        }

        if service_name.trim().is_empty() {
            return Err(OAuthConfigError::EmptyServiceName);
        }
        if supported_scopes.is_empty() {
            return Err(OAuthConfigError::EmptyScopes);
        }

        Ok(Self {
            issuer: issuer_url,
            resource_url: res_url,
            service_name,
            supported_scopes,
            consent_auth: None,
            default_subject: "owner".to_string(),
            consent_cookie_name: "dara_mcp_consent".to_string(),
            code_ttl_secs: 120,
            access_ttl_secs: 15 * 60,
            refresh_ttl_secs: 30 * 24 * 60 * 60,
            consent_ttl_secs: 10 * 60,
            client_ttl_secs: 365 * 24 * 60 * 60,
            max_registered_clients: 500,
        })
    }

    /// Require a non-empty operator passphrase on `POST /consent` before issuing an auth code.
    pub fn with_consent_secret(self, secret: impl Into<String>) -> Result<Self, OAuthConfigError> {
        Ok(self.with_consent_passphrase(SecretPassphrase::try_new(&secret.into())?))
    }

    /// Require an already-validated [`SecretPassphrase`] on `POST /consent`.
    #[must_use]
    pub fn with_consent_passphrase(mut self, secret: SecretPassphrase) -> Self {
        self.consent_auth = Some(ConsentAuth::Secret(secret));
        self
    }

    /// Explicitly opt into protecting `/consent` via external upstream middleware
    /// (for example an authenticated OIDC session layer setting [`ConsentSubject`]).
    #[must_use]
    pub fn with_external_consent_auth(mut self) -> Self {
        self.consent_auth = Some(ConsentAuth::ExternalMiddleware);
        self
    }

    /// Override the server-side default subject recorded on issued grants.
    pub fn with_default_subject(
        self,
        subject: impl Into<String>,
    ) -> Result<Self, OAuthConfigError> {
        self.with_default_subject_inner(subject.into())
    }

    fn with_default_subject_inner(mut self, subject: String) -> Result<Self, OAuthConfigError> {
        let trimmed = subject.trim().to_string();
        if trimmed.is_empty() {
            return Err(OAuthConfigError::EmptySubject);
        }
        self.default_subject = trimmed;
        Ok(self)
    }

    /// Customize the CSRF consent cookie name.
    #[must_use]
    pub fn with_consent_cookie_name(mut self, cookie_name: impl Into<String>) -> Self {
        self.consent_cookie_name = cookie_name.into();
        self
    }

    /// Override token and authorization code lifetimes (in seconds).
    pub fn with_ttls(
        mut self,
        code_ttl_secs: i64,
        access_ttl_secs: i64,
        refresh_ttl_secs: i64,
    ) -> Result<Self, OAuthConfigError> {
        if code_ttl_secs <= 0 || access_ttl_secs <= 0 || refresh_ttl_secs <= 0 {
            return Err(OAuthConfigError::InvalidTtl);
        }
        self.code_ttl_secs = code_ttl_secs;
        self.access_ttl_secs = access_ttl_secs;
        self.refresh_ttl_secs = refresh_ttl_secs;
        Ok(self)
    }

    /// Base issuer string without a trailing slash.
    #[must_use]
    pub fn issuer_base(&self) -> String {
        self.issuer.as_str().trim_end_matches('/').to_string()
    }

    /// Resource path suffix (for example `"/mcp"`), used for RFC 9728 subpath metadata.
    #[must_use]
    pub fn resource_path(&self) -> &str {
        self.resource_url.path()
    }

    /// Validate a whitespace-separated scope string against `supported_scopes`.
    ///
    /// When `raw` is `None` or empty, returns all `supported_scopes`.
    pub fn parse_requested_scopes(&self, raw: Option<&str>) -> Result<Vec<Scope>, &'static str> {
        let Some(text) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(self.supported_scopes.clone());
        };
        let mut out = Vec::new();
        for token in text.split_ascii_whitespace() {
            let Some(found) = self.supported_scopes.iter().find(|s| s.as_str() == token) else {
                return Err("invalid_scope");
            };
            if !out.contains(found) {
                out.push(found.clone());
            }
        }
        Ok(out)
    }
}
