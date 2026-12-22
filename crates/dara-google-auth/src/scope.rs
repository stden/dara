//! Google OAuth 2.0 scope URIs.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Read/write Google Sheets v4 OAuth scope.
pub const SHEETS_SCOPE: &str = "https://www.googleapis.com/auth/spreadsheets";
/// Read-only Google Sheets v4 OAuth scope.
pub const SHEETS_READONLY_SCOPE: &str = "https://www.googleapis.com/auth/spreadsheets.readonly";
/// Read/write Google Search Console OAuth scope (sitemap submit and delete).
pub const WEBMASTERS_SCOPE: &str = "https://www.googleapis.com/auth/webmasters";
/// Read-only Google Search Console OAuth scope.
pub const WEBMASTERS_READONLY_SCOPE: &str = "https://www.googleapis.com/auth/webmasters.readonly";

/// Google OAuth 2.0 scope URI requested during service-account assertion exchange.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct OAuthScope(String);

impl OAuthScope {
    /// Read/write Google Sheets v4 scope ([`SHEETS_SCOPE`]).
    #[must_use]
    pub fn sheets() -> Self {
        Self::from(SHEETS_SCOPE)
    }

    /// Read-only Google Sheets v4 scope ([`SHEETS_READONLY_SCOPE`]).
    #[must_use]
    pub fn sheets_readonly() -> Self {
        Self::from(SHEETS_READONLY_SCOPE)
    }

    /// Read/write Google Search Console scope ([`WEBMASTERS_SCOPE`]).
    #[must_use]
    pub fn webmasters() -> Self {
        Self::from(WEBMASTERS_SCOPE)
    }

    /// Read-only Google Search Console scope ([`WEBMASTERS_READONLY_SCOPE`]).
    #[must_use]
    pub fn webmasters_readonly() -> Self {
        Self::from(WEBMASTERS_READONLY_SCOPE)
    }

    /// Borrow the scope URI.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for OAuthScope {
    fn from(scope: &str) -> Self {
        Self(scope.to_string())
    }
}

impl From<String> for OAuthScope {
    fn from(scope: String) -> Self {
        Self(scope)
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
