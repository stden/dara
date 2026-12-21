//! Google Service Account JWT assertion builder and authentication modes.

use std::{
    fmt,
    time::{SystemTime, UNIX_EPOCH},
};

use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use serde::{Deserialize, Serialize};

use crate::client::SheetsError;

/// Default Google OAuth 2.0 token endpoint for service-account JWT assertions.
pub const DEFAULT_GOOGLE_TOKEN_URI: &str = "https://oauth2.googleapis.com/token";
/// Read/write Google Sheets v4 OAuth scope.
pub const SHEETS_SCOPE: &str = "https://www.googleapis.com/auth/spreadsheets";
/// Read-only Google Sheets v4 OAuth scope.
pub const SHEETS_READONLY_SCOPE: &str = "https://www.googleapis.com/auth/spreadsheets.readonly";

/// Google OAuth 2.0 scope URI requested during service-account assertion exchange.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct OAuthScope(String);

impl OAuthScope {
    /// Standard read/write Google Sheets v4 OAuth scope.
    #[must_use]
    pub fn sheets() -> Self {
        Self(SHEETS_SCOPE.to_string())
    }

    /// Standard read-only Google Sheets v4 OAuth scope.
    #[must_use]
    pub fn sheets_readonly() -> Self {
        Self(SHEETS_READONLY_SCOPE.to_string())
    }

    /// Borrow the scope URI slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for OAuthScope {
    fn from(s: &str) -> Self {
        Self(s.to_string())
    }
}

impl From<String> for OAuthScope {
    fn from(s: String) -> Self {
        Self(s)
    }
}

impl AsRef<str> for OAuthScope {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for OAuthScope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Static Google OAuth 2.0 Bearer access token with redacted [`fmt::Debug`].
#[derive(Clone, PartialEq, Eq)]
pub struct AccessToken(String);

impl AccessToken {
    /// Borrow the raw Bearer access token slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for AccessToken {
    fn from(s: &str) -> Self {
        Self(s.to_string())
    }
}

impl From<String> for AccessToken {
    fn from(s: String) -> Self {
        Self(s)
    }
}

impl fmt::Debug for AccessToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AccessToken([REDACTED])")
    }
}

/// Signing material for a Google OAuth 2.0 JWT bearer assertion.
#[derive(Clone)]
pub enum AssertionKey {
    /// Standard Google Service Account RS256 PEM private key (`private_key` field in JSON).
    RsaPem(String),
    /// Symmetric HS256 secret key used for offline/hermetic `wiremock` assertion tests.
    Hs256Secret(Vec<u8>),
}

/// Service account credentials parsed from Google Cloud JSON or constructed programmatically.
#[derive(Clone, Deserialize)]
pub struct ServiceAccountKey {
    pub client_email: String,
    pub private_key: String,
    #[serde(default)]
    pub private_key_id: Option<String>,
    #[serde(default = "default_token_uri")]
    pub token_uri: String,
    #[serde(skip)]
    override_key: Option<AssertionKey>,
}

fn default_token_uri() -> String {
    DEFAULT_GOOGLE_TOKEN_URI.to_string()
}

impl std::fmt::Debug for ServiceAccountKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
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

#[derive(Deserialize)]
pub(crate) struct OAuthTokenResponse {
    pub access_token: String,
    #[serde(default = "default_expires_in")]
    pub expires_in: u64,
}

const fn default_expires_in() -> u64 {
    3600
}

impl ServiceAccountKey {
    /// Parse a Google Service Account JSON document.
    pub fn from_json_str(raw: &str) -> Result<Self, SheetsError> {
        serde_json::from_str(raw).map_err(|e| SheetsError::Auth(format!("invalid key JSON: {e}")))
    }

    /// Construct a service-account credential using an explicit [`AssertionKey`].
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

    /// Build and sign a 1-hour OAuth 2.0 JWT assertion for `scopes`.
    pub fn build_jwt_assertion(&self, scopes: &[OAuthScope]) -> Result<String, SheetsError> {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let now = i64::try_from(secs).unwrap_or(i64::MAX);
        let scope_str = scopes
            .iter()
            .map(OAuthScope::as_str)
            .collect::<Vec<_>>()
            .join(" ");
        let claims = AssertionClaims {
            iss: &self.client_email,
            scope: scope_str,
            aud: &self.token_uri,
            iat: now,
            exp: now + 3600,
        };

        let (alg, enc_key) = match &self.override_key {
            Some(AssertionKey::Hs256Secret(secret)) => (
                Algorithm::HS256,
                EncodingKey::from_secret(secret)
                    .map_err(|e| SheetsError::Auth(format!("invalid HS256 secret: {e}")))?,
            ),
            Some(AssertionKey::RsaPem(pem)) => (
                Algorithm::RS256,
                EncodingKey::from_rsa_pem(pem.as_bytes())
                    .map_err(|e| SheetsError::Auth(format!("invalid RSA PEM key: {e}")))?,
            ),
            None => (
                Algorithm::RS256,
                EncodingKey::from_rsa_pem(self.private_key.as_bytes())
                    .map_err(|e| SheetsError::Auth(format!("invalid RSA PEM key: {e}")))?,
            ),
        };

        let mut header = Header::new(alg);
        header.typ = Some("JWT".to_string());
        header.kid.clone_from(&self.private_key_id);
        encode(&header, &claims, &enc_key).map_err(SheetsError::from)
    }

    pub(crate) async fn exchange_token(
        &self,
        http: &reqwest::Client,
        scopes: &[OAuthScope],
    ) -> Result<OAuthTokenResponse, SheetsError> {
        let assertion = self.build_jwt_assertion(scopes)?;
        let resp = http
            .post(&self.token_uri)
            .form(&[
                ("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"),
                ("assertion", assertion.as_str()),
            ])
            .send()
            .await?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(SheetsError::Auth(format!(
                "token exchange failed (HTTP {status}): {body}"
            )));
        }
        resp.json::<OAuthTokenResponse>()
            .await
            .map_err(|e| SheetsError::Auth(format!("invalid token response: {e}")))
    }
}

/// Authentication configuration for [`crate::SheetsClient`].
#[derive(Debug, Clone)]
pub enum AuthConfig {
    /// Static OAuth 2.0 Bearer access token.
    AccessToken(AccessToken),
    /// Google Service Account with automatic JWT assertion exchange and caching.
    ServiceAccount {
        key: ServiceAccountKey,
        scopes: Vec<OAuthScope>,
    },
}

impl AuthConfig {
    /// Authenticate with a pre-issued OAuth 2.0 access token.
    #[must_use]
    pub fn access_token(token: impl Into<AccessToken>) -> Self {
        Self::AccessToken(token.into())
    }

    /// Authenticate with a [`ServiceAccountKey`] and default [`OAuthScope::sheets`].
    #[must_use]
    pub fn service_account(key: ServiceAccountKey) -> Self {
        Self::ServiceAccount {
            key,
            scopes: vec![OAuthScope::sheets()],
        }
    }

    /// Authenticate with a [`ServiceAccountKey`] and custom [`OAuthScope`] entries.
    #[must_use]
    pub fn service_account_with_scopes(key: ServiceAccountKey, scopes: Vec<OAuthScope>) -> Self {
        Self::ServiceAccount { key, scopes }
    }
}
