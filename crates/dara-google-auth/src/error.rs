//! Error type shared by key parsing, assertion signing, and token exchange.

use thiserror::Error;

/// Errors returned by the Google service-account OAuth 2.0 flow.
#[derive(Debug, Error)]
pub enum GoogleAuthError {
    /// The service-account key could not be read, parsed, or used for signing.
    #[error("invalid service-account key: {0}")]
    InvalidKey(String),
    /// The JWT assertion could not be encoded.
    #[error("JWT signing error: {0}")]
    Jwt(#[from] jsonwebtoken::errors::Error),
    /// The token endpoint could not be reached.
    #[error("HTTP transport error: {0}")]
    Http(#[from] reqwest::Error),
    /// The token endpoint rejected the assertion.
    ///
    /// `message` is `error: error_description` from a standard OAuth 2.0 error body,
    /// or the raw body when it is not JSON.
    #[error("token exchange failed (HTTP {status}): {message}")]
    TokenExchange { status: u16, message: String },
    /// The token endpoint answered with a body that is not a valid token response.
    #[error("invalid token response: {0}")]
    InvalidTokenResponse(String),
}
