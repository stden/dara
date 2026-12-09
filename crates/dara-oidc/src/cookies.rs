//! Signed `HttpOnly; SameSite=Lax` state and session JWT cookies.

use axum::http::{header, HeaderMap, HeaderValue};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::Utc;
use jsonwebtoken::{decode, encode, Algorithm, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::config::{OidcConfig, OidcError, OidcUser};

/// Generate a 256-bit URL-safe random token for CSRF `state`, `nonce`, and PKCE `code_verifier`.
#[must_use]
pub fn random_token() -> String {
    let mut bytes = [0u8; 32];
    let _ = getrandom::getrandom(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Compute RFC 7636 `S256` challenge from `verifier`.
#[must_use]
pub fn pkce_s256_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

/// Constant-time string comparison via SHA-256 + [`subtle::ConstantTimeEq`].
#[must_use]
pub fn ct_eq(left: &str, right: &str) -> bool {
    let lh = Sha256::digest(left.as_bytes());
    let rh = Sha256::digest(right.as_bytes());
    bool::from(lh.ct_eq(&rh))
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct AttemptClaims {
    pub kind: String,
    pub state: String,
    pub nonce: String,
    pub pkce_verifier: String,
    pub iat: i64,
    pub exp: i64,
}

#[derive(Debug, Serialize, Deserialize)]
struct SessionClaims {
    kind: String,
    user: OidcUser,
    iat: i64,
    exp: i64,
}

/// Signs and verifies browser login-attempt and session JWTs using HS256.
#[derive(Clone)]
pub struct SessionManager {
    encoding_key: EncodingKey,
    decoding_key: DecodingKey,
}

impl SessionManager {
    /// Construct a [`SessionManager`] requiring at least 32 bytes of secret entropy.
    pub fn try_new(secret: &[u8]) -> Result<Self, OidcError> {
        if secret.len() < 32 {
            return Err(OidcError::WeakSessionSecret);
        }
        Ok(Self {
            encoding_key: EncodingKey::from_secret(secret),
            decoding_key: DecodingKey::from_secret(secret),
        })
    }

    pub(crate) fn sign_attempt(
        &self,
        state: &str,
        nonce: &str,
        pkce_verifier: &str,
        ttl_secs: i64,
    ) -> Result<String, OidcError> {
        let now = Utc::now().timestamp();
        let claims = AttemptClaims {
            kind: "oidc_attempt".to_string(),
            state: state.to_string(),
            nonce: nonce.to_string(),
            pkce_verifier: pkce_verifier.to_string(),
            iat: now,
            exp: now.saturating_add(ttl_secs),
        };
        encode(&Header::new(Algorithm::HS256), &claims, &self.encoding_key)
            .map_err(|_| OidcError::InvalidCallback("failed to sign attempt"))
    }

    pub(crate) fn verify_attempt(&self, token: &str) -> Result<AttemptClaims, OidcError> {
        let mut validation = Validation::new(Algorithm::HS256);
        validation.leeway = 5;
        let data = decode::<AttemptClaims>(token, &self.decoding_key, &validation)
            .map_err(|_| OidcError::InvalidCallback("invalid or expired state cookie"))?;
        if data.claims.kind != "oidc_attempt" {
            return Err(OidcError::InvalidCallback("unexpected token kind"));
        }
        Ok(data.claims)
    }

    /// Issue a signed session JWT for `user`.
    pub fn issue_session(&self, user: &OidcUser, ttl_secs: i64) -> Result<String, OidcError> {
        let now = Utc::now().timestamp();
        let claims = SessionClaims {
            kind: "oidc_session".to_string(),
            user: user.clone(),
            iat: now,
            exp: now.saturating_add(ttl_secs),
        };
        encode(&Header::new(Algorithm::HS256), &claims, &self.encoding_key)
            .map_err(|_| OidcError::Unauthorized)
    }

    /// Verify a signed session JWT and return the authenticated [`OidcUser`].
    pub fn verify_session(&self, token: &str) -> Result<OidcUser, OidcError> {
        let mut validation = Validation::new(Algorithm::HS256);
        validation.leeway = 5;
        let data = decode::<SessionClaims>(token, &self.decoding_key, &validation)
            .map_err(|_| OidcError::Unauthorized)?;
        if data.claims.kind != "oidc_session" {
            return Err(OidcError::Unauthorized);
        }
        Ok(data.claims.user)
    }
}

/// Read a single cookie value by name (rejecting ambiguous duplicate cookies).
#[must_use]
pub fn read_cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut matches = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|part| part.trim().split_once('='))
        .filter(|(k, _)| *k == name)
        .map(|(_, val)| val);
    let first = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    Some(first)
}

/// Format an `HttpOnly; SameSite=Lax` `Set-Cookie` header value.
pub fn build_cookie_header(
    config: &OidcConfig,
    name: &str,
    value: &str,
    max_age_secs: i64,
    path: &str,
) -> Result<HeaderValue, OidcError> {
    let secure_flag = if config.cookie_secure { "; Secure" } else { "" };
    let formatted = format!(
        "{name}={value}; Path={path}; Max-Age={max_age_secs}; HttpOnly; SameSite=Lax{secure_flag}"
    );
    HeaderValue::from_str(&formatted).map_err(|e| OidcError::Http(e.to_string()))
}
