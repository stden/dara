//! HS256 JWT creation, verification, and cryptographically random refresh tokens.

use std::{
    fmt,
    time::{SystemTime, UNIX_EPOCH},
};

use jsonwebtoken::{decode, encode, Algorithm, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use thiserror::Error;

const MIN_SECRET_BYTES: usize = 16;
const DEFAULT_ACCESS_TTL_SECS: u64 = 900;

/// Errors returned by JWT, Axum extractor, and Telegram auth verification helpers.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AuthError {
    /// Invalid configuration (e.g., short secret or zero TTL).
    #[error("invalid auth configuration: {0}")]
    InvalidConfig(String),
    /// Token is missing, malformed, expired, or has an invalid signature/claim.
    #[error("invalid or expired token: {0}")]
    InvalidToken(String),
    /// System CSPRNG failed while generating a random token.
    #[error("random token generation failed: {0}")]
    Random(String),
    /// Telegram Login Widget verification failed (stale `auth_date` or bad HMAC).
    #[error("invalid Telegram login payload: {0}")]
    InvalidTelegramAuth(String),
}

impl From<jsonwebtoken::errors::Error> for AuthError {
    fn from(err: jsonwebtoken::errors::Error) -> Self {
        Self::InvalidToken(err.to_string())
    }
}

/// Redacted HS256 signing secret (minimum 16 bytes).
#[derive(Clone)]
pub struct JwtSecret {
    raw: String,
    encoding_key: EncodingKey,
    decoding_key: DecodingKey,
}

impl PartialEq for JwtSecret {
    fn eq(&self, other: &Self) -> bool {
        self.raw == other.raw
    }
}

impl Eq for JwtSecret {}

impl JwtSecret {
    /// Validate a signing secret of at least 16 non-whitespace bytes.
    pub fn try_new(raw: &str) -> Result<Self, AuthError> {
        let trimmed = raw.trim();
        let (encoding_key, decoding_key) = match (
            EncodingKey::from_secret(trimmed.as_bytes()),
            DecodingKey::from_secret(trimmed.as_bytes()),
        ) {
            (Ok(enc), Ok(dec)) if trimmed.len() >= MIN_SECRET_BYTES => (enc, dec),
            _ => {
                return Err(AuthError::InvalidConfig(format!(
                    "JWT secret must be at least {MIN_SECRET_BYTES} bytes"
                )));
            }
        };
        Ok(Self {
            raw: trimmed.to_string(),
            encoding_key,
            decoding_key,
        })
    }

    /// Borrow the raw secret bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        self.raw.as_bytes()
    }

    pub(crate) fn encoding_key(&self) -> &EncodingKey {
        &self.encoding_key
    }

    pub(crate) fn decoding_key(&self) -> &DecodingKey {
        &self.decoding_key
    }
}

impl fmt::Debug for JwtSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("JwtSecret([REDACTED])")
    }
}

/// Configuration for issuing and validating HS256 access tokens.
#[derive(Debug, Clone)]
pub struct JwtConfig {
    pub secret: JwtSecret,
    pub issuer: String,
    pub audience: String,
    pub access_ttl_secs: u64,
}

impl JwtConfig {
    /// Create a validated [`JwtConfig`] with a default 15-minute access token TTL.
    pub fn try_new(
        secret: JwtSecret,
        issuer: impl Into<String>,
        audience: impl Into<String>,
    ) -> Result<Self, AuthError> {
        let issuer = issuer.into().trim().to_string();
        let audience = audience.into().trim().to_string();
        if issuer.is_empty() || audience.is_empty() {
            return Err(AuthError::InvalidConfig(
                "issuer and audience must be non-empty".to_string(),
            ));
        }
        Ok(Self {
            secret,
            issuer,
            audience,
            access_ttl_secs: DEFAULT_ACCESS_TTL_SECS,
        })
    }

    /// Override the access token lifetime in seconds (must be at least 1).
    pub fn with_access_ttl_secs(mut self, ttl_secs: u64) -> Result<Self, AuthError> {
        if ttl_secs == 0 {
            return Err(AuthError::InvalidConfig(
                "access_ttl_secs must be at least 1".to_string(),
            ));
        }
        self.access_ttl_secs = ttl_secs;
        Ok(self)
    }
}

/// Standard access-token JWT claims with optional email and RBAC role.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccessClaims {
    pub sub: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    pub iss: String,
    pub aud: String,
    pub iat: u64,
    pub exp: u64,
}

impl AccessClaims {
    /// Return `true` when the claims carry a role matching `expected` (case-insensitive).
    #[must_use]
    pub fn has_role(&self, expected: &str) -> bool {
        self.role
            .as_deref()
            .is_some_and(|r| r.eq_ignore_ascii_case(expected))
    }
}

/// Current Unix timestamp in seconds.
#[must_use]
pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Mint a signed HS256 JWT access token for `subject` at Unix timestamp `now_secs`.
pub fn create_access_token_at(
    config: &JwtConfig,
    subject: &str,
    email: Option<String>,
    role: Option<String>,
    now_secs: u64,
) -> Result<String, AuthError> {
    let sub = subject.trim();
    if sub.is_empty() {
        return Err(AuthError::InvalidConfig(
            "subject must be non-empty".to_string(),
        ));
    }
    let claims = AccessClaims {
        sub: sub.to_string(),
        email,
        role,
        iss: config.issuer.clone(),
        aud: config.audience.clone(),
        iat: now_secs,
        exp: now_secs.saturating_add(config.access_ttl_secs),
    };
    encode(
        &Header::new(Algorithm::HS256),
        &claims,
        config.secret.encoding_key(),
    )
    .map_err(AuthError::from)
}

/// Mint a signed HS256 JWT access token using the current system clock.
pub fn create_access_token(
    config: &JwtConfig,
    subject: &str,
    email: Option<String>,
    role: Option<String>,
) -> Result<String, AuthError> {
    create_access_token_at(config, subject, email, role, now_unix_secs())
}

/// Verify an HS256 JWT access token against `config` (signature, issuer, audience, and expiry).
pub fn verify_access_token(config: &JwtConfig, token: &str) -> Result<AccessClaims, AuthError> {
    let mut validation = Validation::new(Algorithm::HS256);
    validation.set_issuer(&[config.issuer.as_str()]);
    validation.set_audience(&[config.audience.as_str()]);
    validation.leeway = 0;

    let data = decode::<AccessClaims>(token.trim(), config.secret.decoding_key(), &validation)?;
    Ok(data.claims)
}

/// Generate a 256-bit cryptographically random hex-encoded refresh token (64 hex chars).
pub fn create_refresh_token() -> Result<String, AuthError> {
    create_refresh_token_with(getrandom::fill)
}

/// Testable variant of [`create_refresh_token`] accepting a custom byte-filling RNG function.
pub fn create_refresh_token_with<F, E>(fill: F) -> Result<String, AuthError>
where
    F: FnOnce(&mut [u8]) -> Result<(), E>,
    E: fmt::Display,
{
    let mut bytes = [0u8; 32];
    fill(&mut bytes).map_err(|e| AuthError::Random(e.to_string()))?;
    Ok(hex::encode(bytes))
}
