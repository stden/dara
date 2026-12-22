//! Credentials and a cloneable access-token provider with early refresh.

use std::{
    fmt,
    sync::Arc,
    time::{Duration, Instant},
};

use tokio::sync::Mutex;

use crate::{
    error::GoogleAuthError, key::ServiceAccountKey, scope::OAuthScope, token::AccessToken,
};

/// How long before expiry a cached token is replaced by default.
pub const DEFAULT_REFRESH_MARGIN: Duration = Duration::from_secs(60);

/// Source of Bearer tokens for Google APIs.
#[derive(Debug, Clone)]
pub enum Credentials {
    /// Pre-issued token, used as is and never refreshed.
    AccessToken(AccessToken),
    /// Service account whose JWT assertions are exchanged for cached tokens.
    ServiceAccount {
        key: ServiceAccountKey,
        scopes: Vec<OAuthScope>,
    },
}

impl Credentials {
    /// Use a pre-issued Bearer token.
    #[must_use]
    pub fn access_token(token: impl Into<AccessToken>) -> Self {
        Self::AccessToken(token.into())
    }

    /// Use a service account requesting `scopes`.
    #[must_use]
    pub fn service_account(key: ServiceAccountKey, scopes: Vec<OAuthScope>) -> Self {
        Self::ServiceAccount { key, scopes }
    }
}

struct CachedToken {
    access_token: AccessToken,
    refresh_at: Instant,
}

/// Returns valid Bearer tokens, exchanging and caching service-account tokens.
///
/// Clones share one cache. Concurrent callers wait for a single in-flight exchange.
/// A cached token is replaced once it is within the refresh margin of its expiry.
#[derive(Clone)]
pub struct TokenProvider {
    credentials: Credentials,
    http: reqwest::Client,
    refresh_margin: Duration,
    cache: Arc<Mutex<Option<CachedToken>>>,
}

impl fmt::Debug for TokenProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TokenProvider")
            .field("credentials", &self.credentials)
            .field("refresh_margin", &self.refresh_margin)
            .finish_non_exhaustive()
    }
}

impl TokenProvider {
    /// Create a provider that exchanges assertions through `http`.
    #[must_use]
    pub fn new(credentials: Credentials, http: reqwest::Client) -> Self {
        Self {
            credentials,
            http,
            refresh_margin: DEFAULT_REFRESH_MARGIN,
            cache: Arc::new(Mutex::new(None)),
        }
    }

    /// Replace cached tokens this long before they expire.
    #[must_use]
    pub fn with_refresh_margin(mut self, margin: Duration) -> Self {
        self.refresh_margin = margin;
        self
    }

    /// Return a Bearer token, exchanging a new one when the cache is empty or stale.
    pub async fn access_token(&self) -> Result<AccessToken, GoogleAuthError> {
        let (key, scopes) = match &self.credentials {
            Credentials::AccessToken(token) => return Ok(token.clone()),
            Credentials::ServiceAccount { key, scopes } => (key, scopes),
        };
        let mut cache = self.cache.lock().await;
        if let Some(cached) = cache
            .as_ref()
            .filter(|cached| Instant::now() < cached.refresh_at)
        {
            return Ok(cached.access_token.clone());
        }
        let issued = key.exchange_token(&self.http, scopes).await?;
        let fetched_at = Instant::now();
        let refresh_at = fetched_at
            .checked_add(issued.expires_in.saturating_sub(self.refresh_margin))
            .unwrap_or(fetched_at);
        *cache = Some(CachedToken {
            access_token: issued.access_token.clone(),
            refresh_at,
        });
        Ok(issued.access_token)
    }

    /// Drop the cached token, e.g. after the API answered `401 Unauthorized`.
    pub async fn invalidate(&self) {
        *self.cache.lock().await = None;
    }
}
