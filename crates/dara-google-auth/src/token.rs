//! Bearer access tokens and token-endpoint responses.

use std::{fmt, time::Duration};

/// OAuth 2.0 Bearer access token whose [`fmt::Debug`] output is redacted.
#[derive(Clone, PartialEq, Eq)]
pub struct AccessToken(String);

impl AccessToken {
    /// Borrow the raw Bearer token.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for AccessToken {
    fn from(token: &str) -> Self {
        Self(token.to_string())
    }
}

impl From<String> for AccessToken {
    fn from(token: String) -> Self {
        Self(token)
    }
}

impl fmt::Debug for AccessToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AccessToken([REDACTED])")
    }
}

/// Access token issued by the token endpoint for a signed assertion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenResponse {
    /// Bearer token to send as `Authorization: Bearer ...`.
    pub access_token: AccessToken,
    /// Lifetime reported by the token endpoint (one hour when omitted).
    pub expires_in: Duration,
}
