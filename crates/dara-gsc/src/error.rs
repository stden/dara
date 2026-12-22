//! Error type and the mapping of Google API error bodies.

use dara_google_auth::GoogleAuthError;
use serde::Deserialize;
use thiserror::Error;

/// Errors returned by [`crate::GscClient`].
#[derive(Debug, Error)]
pub enum GscError {
    /// No access token could be obtained.
    #[error("Google authentication error: {0}")]
    Auth(#[from] GoogleAuthError),
    /// The API could not be reached.
    #[error("HTTP transport error: {0}")]
    Http(#[from] reqwest::Error),
    /// The API answered with a non-success status.
    #[error("Search Console API error (HTTP {http_status}): {message}")]
    Api {
        /// HTTP status code.
        http_status: u16,
        /// Google canonical status such as `PERMISSION_DENIED`, when the body has one.
        status: Option<String>,
        /// First `errors[].reason` such as `forbidden`, when the body has one.
        reason: Option<String>,
        /// Google's error message, or the raw body when it is not a Google error envelope.
        message: String,
    },
    /// A success response did not match the expected JSON shape.
    #[error("invalid Search Console response: {0}")]
    Decode(#[from] serde_json::Error),
}

/// Google API error envelope: `{"error": {"code", "message", "status", "errors": [...]}}`.
#[derive(Deserialize)]
struct ErrorEnvelope {
    error: ErrorBody,
}

#[derive(Deserialize)]
struct ErrorBody {
    #[serde(default)]
    message: String,
    status: Option<String>,
    #[serde(default)]
    errors: Vec<ErrorItem>,
}

#[derive(Deserialize)]
struct ErrorItem {
    reason: Option<String>,
}

impl GscError {
    /// Map a non-success response body to [`GscError::Api`].
    pub(crate) fn from_api_body(http_status: u16, body: &str) -> Self {
        match serde_json::from_str::<ErrorEnvelope>(body) {
            Ok(envelope) => Self::Api {
                http_status,
                status: envelope.error.status,
                reason: envelope
                    .error
                    .errors
                    .into_iter()
                    .find_map(|item| item.reason),
                message: envelope.error.message,
            },
            Err(_) => Self::Api {
                http_status,
                status: None,
                reason: None,
                message: body.to_string(),
            },
        }
    }
}
