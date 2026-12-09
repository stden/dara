//! Parameterized configuration and scope types for Remote MCP OAuth 2.1.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use url::Url;

/// Errors returned when constructing [`Scope`] or [`McpOAuthConfig`].
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum OAuthConfigError {
    #[error("invalid URL for {field}: {reason}")]
    InvalidUrl { field: &'static str, reason: String },
    #[error("invalid OAuth scope '{0}'")]
    InvalidScope(String),
    #[error("at least one supported scope must be configured")]
    EmptyScopes,
    #[error("service_name cannot be empty")]
    EmptyServiceName,
    #[error("TTL values must be positive")]
    InvalidTtl,
}

/// Validated RFC 6749 OAuth 2.0 scope token (`%x21 / %x23-5B / %x5D-7E`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Scope(String);

impl Scope {
    /// Validate and construct an OAuth [`Scope`].
    pub fn try_new(raw: impl Into<String>) -> Result<Self, OAuthConfigError> {
        let value = raw.into();
        if value.is_empty() || value.len() > 128 {
            return Err(OAuthConfigError::InvalidScope(value));
        }
        let valid = value
            .bytes()
            .all(|b| b == 0x21 || (0x23..=0x5B).contains(&b) || (0x5D..=0x7E).contains(&b));
        if !valid {
            return Err(OAuthConfigError::InvalidScope(value));
        }
        Ok(Self(value))
    }

    /// Borrow the scope string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for Scope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Fully parameterized Remote MCP OAuth 2.1 configuration.
#[derive(Debug, Clone)]
pub struct McpOAuthConfig {
    /// Authorization server issuer origin (for example `https://auth.example.test`).
    pub issuer: Url,
    /// Canonical protected MCP resource URL (for example `https://auth.example.test/mcp`).
    pub resource_url: Url,
    /// Human-readable service title shown in metadata and on `/consent`.
    pub service_name: String,
    /// Supported OAuth scopes advertised in discovery metadata.
    pub supported_scopes: Vec<Scope>,
    /// Optional operator passphrase required on the built-in `/consent` HTML form.
    pub consent_secret: Option<String>,
    /// Cookie name used to bind `/authorize` -> `/consent` against CSRF.
    pub consent_cookie_name: String,
    /// Authorization code lifetime in seconds (default `120`).
    pub code_ttl_secs: i64,
    /// Access token lifetime in seconds (default `900`).
    pub access_ttl_secs: i64,
    /// Refresh token lifetime in seconds (default `2_592_000` / 30 days).
    pub refresh_ttl_secs: i64,
    /// Pending consent request lifetime in seconds (default `600`).
    pub consent_ttl_secs: i64,
    /// Dynamic client registration lifetime in seconds (default `31_536_000` / 365 days).
    pub client_ttl_secs: i64,
    /// Maximum registered dynamic clients kept in memory before idle eviction.
    pub max_registered_clients: usize,
}

impl McpOAuthConfig {
    /// Construct a validated [`McpOAuthConfig`].
    pub fn try_new(
        issuer: &str,
        resource_url: &str,
        service_name: impl Into<String>,
        supported_scopes: Vec<Scope>,
    ) -> Result<Self, OAuthConfigError> {
        let issuer_url = Url::parse(issuer).map_err(|err| OAuthConfigError::InvalidUrl {
            field: "issuer",
            reason: err.to_string(),
        })?;
        if !matches!(issuer_url.scheme(), "https" | "http") || issuer_url.host_str().is_none() {
            return Err(OAuthConfigError::InvalidUrl {
                field: "issuer",
                reason: "must be an HTTP or HTTPS URL with a host".to_string(),
            });
        }

        let res_url = Url::parse(resource_url).map_err(|err| OAuthConfigError::InvalidUrl {
            field: "resource_url",
            reason: err.to_string(),
        })?;
        if !matches!(res_url.scheme(), "https" | "http") || res_url.host_str().is_none() {
            return Err(OAuthConfigError::InvalidUrl {
                field: "resource_url",
                reason: "must be an HTTP or HTTPS URL with a host".to_string(),
            });
        }

        let service_name = service_name.into();
        if service_name.trim().is_empty() {
            return Err(OAuthConfigError::EmptyServiceName);
        }
        if supported_scopes.is_empty() {
            return Err(OAuthConfigError::EmptyScopes);
        }

        Ok(Self {
            issuer: issuer_url,
            resource_url: res_url,
            service_name,
            supported_scopes,
            consent_secret: None,
            consent_cookie_name: "dara_mcp_consent".to_string(),
            code_ttl_secs: 120,
            access_ttl_secs: 15 * 60,
            refresh_ttl_secs: 30 * 24 * 60 * 60,
            consent_ttl_secs: 10 * 60,
            client_ttl_secs: 365 * 24 * 60 * 60,
            max_registered_clients: 500,
        })
    }

    /// Require an operator passphrase on `POST /consent` before issuing an auth code.
    #[must_use]
    pub fn with_consent_secret(mut self, secret: impl Into<String>) -> Self {
        self.consent_secret = Some(secret.into());
        self
    }

    /// Customize the CSRF consent cookie name.
    #[must_use]
    pub fn with_consent_cookie_name(mut self, cookie_name: impl Into<String>) -> Self {
        self.consent_cookie_name = cookie_name.into();
        self
    }

    /// Override token and authorization code lifetimes (in seconds).
    pub fn with_ttls(
        mut self,
        code_ttl_secs: i64,
        access_ttl_secs: i64,
        refresh_ttl_secs: i64,
    ) -> Result<Self, OAuthConfigError> {
        if code_ttl_secs <= 0 || access_ttl_secs <= 0 || refresh_ttl_secs <= 0 {
            return Err(OAuthConfigError::InvalidTtl);
        }
        self.code_ttl_secs = code_ttl_secs;
        self.access_ttl_secs = access_ttl_secs;
        self.refresh_ttl_secs = refresh_ttl_secs;
        Ok(self)
    }

    /// Base issuer string without a trailing slash.
    #[must_use]
    pub fn issuer_base(&self) -> String {
        self.issuer.as_str().trim_end_matches('/').to_string()
    }

    /// Resource path suffix (for example `"/mcp"`), used for RFC 9728 subpath metadata.
    #[must_use]
    pub fn resource_path(&self) -> &str {
        let p = self.resource_url.path();
        if p.is_empty() {
            "/"
        } else {
            p
        }
    }

    /// Validate a whitespace-separated scope string against `supported_scopes`.
    ///
    /// When `raw` is `None` or empty, returns all `supported_scopes`.
    pub fn parse_requested_scopes(&self, raw: Option<&str>) -> Result<Vec<Scope>, &'static str> {
        let Some(text) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(self.supported_scopes.clone());
        };
        let mut out = Vec::new();
        for token in text.split_ascii_whitespace() {
            let Some(found) = self.supported_scopes.iter().find(|s| s.as_str() == token) else {
                return Err("invalid_scope");
            };
            if !out.contains(found) {
                out.push(found.clone());
            }
        }
        if out.is_empty() {
            return Err("invalid_scope");
        }
        Ok(out)
    }
}
