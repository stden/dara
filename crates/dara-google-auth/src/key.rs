//! Service-account keys, signed JWT bearer assertions, and the token exchange.

use std::{
    fmt,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use serde::{Deserialize, Serialize};

use crate::{
    error::GoogleAuthError,
    scope::OAuthScope,
    token::{AccessToken, TokenResponse},
};

/// Default Google OAuth 2.0 token endpoint for service-account JWT assertions.
pub const DEFAULT_GOOGLE_TOKEN_URI: &str = "https://oauth2.googleapis.com/token";

const JWT_BEARER_GRANT_TYPE: &str = "urn:ietf:params:oauth:grant-type:jwt-bearer";
/// Google accepts assertions valid for at most one hour.
const ASSERTION_LIFETIME_SECS: i64 = 3600;
const DEFAULT_EXPIRES_IN_SECS: u64 = 3600;

/// Signing material for a JWT bearer assertion.
#[derive(Clone)]
pub enum AssertionKey {
    /// RS256 PEM private key, as in the `private_key` field of a Google JSON key.
    RsaPem(String),
    /// Symmetric HS256 secret for hermetic tests against a mock token endpoint.
    Hs256Secret(Vec<u8>),
}

/// Google Cloud service-account credentials.
#[derive(Clone, Deserialize)]
pub struct ServiceAccountKey {
    /// Service-account e-mail used as the assertion issuer.
    pub client_email: String,
    /// RS256 PEM private key (ignored when an explicit [`AssertionKey`] is set).
    pub private_key: String,
    /// Key identifier placed in the JWT `kid` header.
    #[serde(default)]
    pub private_key_id: Option<String>,
    /// Token endpoint, also used as the assertion audience.
    #[serde(default = "default_token_uri")]
    pub token_uri: String,
    #[serde(skip)]
    override_key: Option<AssertionKey>,
}

fn default_token_uri() -> String {
    DEFAULT_GOOGLE_TOKEN_URI.to_string()
}

impl fmt::Debug for ServiceAccountKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServiceAccountKey")
            .field("client_email", &self.client_email)
            .field("token_uri", &self.token_uri)
            .finish_non_exhaustive()
    }
}

#[derive(Serialize)]
struct AssertionClaims<'a> {
    iss: &'a str,
    scope: String,
    aud: &'a str,
    iat: i64,
    exp: i64,
}

impl ServiceAccountKey {
    /// Parse a Google service-account JSON key.
    pub fn from_json_str(raw: &str) -> Result<Self, GoogleAuthError> {
        serde_json::from_str(raw)
            .map_err(|e| GoogleAuthError::InvalidKey(format!("malformed key JSON: {e}")))
    }

    /// Read and parse a Google service-account JSON key file.
    pub fn from_file(path: &Path) -> Result<Self, GoogleAuthError> {
        let raw = std::fs::read_to_string(path).map_err(|e| {
            GoogleAuthError::InvalidKey(format!("cannot read {}: {e}", path.display()))
        })?;
        Self::from_json_str(&raw)
    }

    /// Construct credentials that sign with an explicit [`AssertionKey`].
    #[must_use]
    pub fn with_assertion_key(
        client_email: impl Into<String>,
        token_uri: impl Into<String>,
        private_key_id: Option<String>,
        key: AssertionKey,
    ) -> Self {
        Self {
            client_email: client_email.into(),
            private_key: String::new(),
            private_key_id,
            token_uri: token_uri.into(),
            override_key: Some(key),
        }
    }

    /// Replace the token endpoint (and assertion audience), e.g. with a local mock server.
    #[must_use]
    pub fn with_token_uri(mut self, token_uri: impl Into<String>) -> Self {
        self.token_uri = token_uri.into();
        self
    }

    /// Build and sign a one-hour JWT bearer assertion requesting `scopes`.
    pub fn build_jwt_assertion(&self, scopes: &[OAuthScope]) -> Result<String, GoogleAuthError> {
        let (algorithm, signing_key) = self.signing_key()?;
        let issued_at = unix_now();
        let claims = AssertionClaims {
            iss: &self.client_email,
            scope: scopes
                .iter()
                .map(OAuthScope::as_str)
                .collect::<Vec<_>>()
                .join(" "),
            aud: &self.token_uri,
            iat: issued_at,
            exp: issued_at.saturating_add(ASSERTION_LIFETIME_SECS),
        };
        let mut header = Header::new(algorithm);
        header.typ = Some("JWT".to_string());
        header.kid.clone_from(&self.private_key_id);
        encode(&header, &claims, &signing_key).map_err(GoogleAuthError::Jwt)
    }

    /// Sign an assertion for `scopes` and exchange it for an access token.
    pub async fn exchange_token(
        &self,
        http: &reqwest::Client,
        scopes: &[OAuthScope],
    ) -> Result<TokenResponse, GoogleAuthError> {
        let assertion = self.build_jwt_assertion(scopes)?;
        let response = http
            .post(&self.token_uri)
            .form(&[
                ("grant_type", JWT_BEARER_GRANT_TYPE),
                ("assertion", assertion.as_str()),
            ])
            .send()
            .await?;
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(GoogleAuthError::TokenExchange {
                status: status.as_u16(),
                message: oauth_error_message(&body),
            });
        }
        parse_token_response(&body)
    }

    fn signing_key(&self) -> Result<(Algorithm, EncodingKey), GoogleAuthError> {
        match &self.override_key {
            Some(AssertionKey::Hs256Secret(secret)) => EncodingKey::from_secret(secret)
                .map(|key| (Algorithm::HS256, key))
                .map_err(|e| GoogleAuthError::InvalidKey(format!("invalid HS256 secret: {e}"))),
            Some(AssertionKey::RsaPem(pem)) => rsa_signing_key(pem),
            None => rsa_signing_key(&self.private_key),
        }
    }
}

fn rsa_signing_key(pem: &str) -> Result<(Algorithm, EncodingKey), GoogleAuthError> {
    EncodingKey::from_rsa_pem(pem.as_bytes())
        .map(|key| (Algorithm::RS256, key))
        .map_err(|e| GoogleAuthError::InvalidKey(format!("invalid RSA PEM private key: {e}")))
}

fn unix_now() -> i64 {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    i64::try_from(secs).unwrap_or(i64::MAX)
}

#[derive(Deserialize)]
struct WireTokenResponse {
    access_token: String,
    #[serde(default = "default_expires_in")]
    expires_in: u64,
}

fn default_expires_in() -> u64 {
    DEFAULT_EXPIRES_IN_SECS
}

fn parse_token_response(body: &str) -> Result<TokenResponse, GoogleAuthError> {
    serde_json::from_str::<WireTokenResponse>(body)
        .map(|wire| TokenResponse {
            access_token: AccessToken::from(wire.access_token),
            expires_in: Duration::from_secs(wire.expires_in),
        })
        .map_err(|e| GoogleAuthError::InvalidTokenResponse(e.to_string()))
}

/// Standard OAuth 2.0 error body (RFC 6749, section 5.2).
#[derive(Deserialize)]
struct OAuthErrorBody {
    error: String,
    #[serde(default)]
    error_description: Option<String>,
}

fn oauth_error_message(body: &str) -> String {
    match serde_json::from_str::<OAuthErrorBody>(body) {
        Ok(OAuthErrorBody {
            error,
            error_description: Some(description),
        }) => format!("{error}: {description}"),
        Ok(OAuthErrorBody {
            error,
            error_description: None,
        }) => error,
        Err(_) => body.to_string(),
    }
}
