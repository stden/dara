//! Google Service Account JWT assertion builder and authentication modes.

use chrono::Utc;
use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use serde::{Deserialize, Serialize};

use crate::client::SheetsError;

/// Default Google OAuth 2.0 token endpoint for service-account JWT assertions.
pub const DEFAULT_GOOGLE_TOKEN_URI: &str = "https://oauth2.googleapis.com/token";
/// Read/write Google Sheets v4 OAuth scope.
pub const SHEETS_SCOPE: &str = "https://www.googleapis.com/auth/spreadsheets";
/// Read-only Google Sheets v4 OAuth scope.
pub const SHEETS_READONLY_SCOPE: &str = "https://www.googleapis.com/auth/spreadsheets.readonly";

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
    pub fn build_jwt_assertion(&self, scopes: &[String]) -> Result<String, SheetsError> {
        let now = Utc::now().timestamp();
        let claims = AssertionClaims {
            iss: &self.client_email,
            scope: scopes.join(" "),
            aud: &self.token_uri,
            iat: now,
            exp: now + 3600,
        };

        let (alg, enc_key) = match &self.override_key {
            Some(AssertionKey::Hs256Secret(secret)) => {
                (Algorithm::HS256, EncodingKey::from_secret(secret))
            }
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
        encode(&header, &claims, &enc_key)
            .map_err(|e| SheetsError::Auth(format!("JWT signing failed: {e}")))
    }

    pub(crate) async fn exchange_token(
        &self,
        http: &reqwest::Client,
        scopes: &[String],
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
    AccessToken(String),
    /// Google Service Account with automatic JWT assertion exchange and caching.
    ServiceAccount {
        key: ServiceAccountKey,
        scopes: Vec<String>,
    },
}

impl AuthConfig {
    /// Authenticate with a pre-issued OAuth 2.0 access token.
    #[must_use]
    pub fn access_token(token: impl Into<String>) -> Self {
        Self::AccessToken(token.into())
    }

    /// Authenticate with a [`ServiceAccountKey`] and default [`SHEETS_SCOPE`].
    #[must_use]
    pub fn service_account(key: ServiceAccountKey) -> Self {
        Self::ServiceAccount {
            key,
            scopes: vec![SHEETS_SCOPE.to_string()],
        }
    }

    /// Authenticate with a [`ServiceAccountKey`] and custom OAuth scopes.
    #[must_use]
    pub fn service_account_with_scopes(key: ServiceAccountKey, scopes: Vec<String>) -> Self {
        Self::ServiceAccount { key, scopes }
    }
}
