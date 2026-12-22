//! Authentication modes for [`crate::SheetsClient`].
//!
//! The service-account JWT flow lives in `dara-google-auth`; its types are
//! re-exported here so existing `dara_gsheets::auth::*` paths keep working.

use dara_google_auth::Credentials;
pub use dara_google_auth::{
    AccessToken, AssertionKey, GoogleAuthError, OAuthScope, ServiceAccountKey,
    DEFAULT_GOOGLE_TOKEN_URI, SHEETS_READONLY_SCOPE, SHEETS_SCOPE,
};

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

    pub(crate) fn into_credentials(self) -> Credentials {
        match self {
            Self::AccessToken(token) => Credentials::AccessToken(token),
            Self::ServiceAccount { key, scopes } => Credentials::ServiceAccount { key, scopes },
        }
    }
}
