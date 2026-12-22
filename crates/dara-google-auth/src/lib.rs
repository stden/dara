#![forbid(unsafe_code)]
//! Google service-account OAuth 2.0 JWT bearer flow (RFC 7523).
//!
//! - [`ServiceAccountKey`] parses Google Cloud JSON keys and signs one-hour assertions.
//! - [`ServiceAccountKey::exchange_token`] trades an assertion for an access token.
//! - [`TokenProvider`] caches that token and refreshes it before it expires.
//!
//! The token endpoint comes from the key's `token_uri`; override it with
//! [`ServiceAccountKey::with_token_uri`] to test against a local mock server.
//!
//! # Example
//!
//! ```no_run
//! use std::path::Path;
//!
//! use dara_google_auth::{Credentials, OAuthScope, ServiceAccountKey, TokenProvider};
//!
//! # async fn run() -> Result<(), dara_google_auth::GoogleAuthError> {
//! let key = ServiceAccountKey::from_file(Path::new("service-account.json"))?;
//! let provider = TokenProvider::new(
//!     Credentials::service_account(key, vec![OAuthScope::webmasters_readonly()]),
//!     reqwest::Client::new(),
//! );
//! let token = provider.access_token().await?;
//! assert!(!token.as_str().is_empty());
//! # Ok(())
//! # }
//! ```

mod error;
mod key;
mod provider;
mod scope;
mod token;

pub use error::GoogleAuthError;
pub use key::{AssertionKey, ServiceAccountKey, DEFAULT_GOOGLE_TOKEN_URI};
pub use provider::{Credentials, TokenProvider, DEFAULT_REFRESH_MARGIN};
pub use scope::{
    OAuthScope, SHEETS_READONLY_SCOPE, SHEETS_SCOPE, WEBMASTERS_READONLY_SCOPE, WEBMASTERS_SCOPE,
};
pub use token::{AccessToken, TokenResponse};
