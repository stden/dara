//! Pluggable persistence trait [`OAuthStore`] and thread-safe [`InMemoryOAuthStore`].

use std::{collections::HashMap, future::Future, pin::Pin, sync::RwLock};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    config::{ClientId, GrantId, Scope, TokenHash},
    crypto::unix_timestamp_secs,
};

/// Boxed async future returned by [`OAuthStore`] methods for `dyn OAuthStore` compatibility.
pub type StoreFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Storage backend failure.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum OAuthStoreError {
    #[error("storage backend error: {0}")]
    Backend(String),
}

/// Registered public OAuth 2.1 PKCE client metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientRecord {
    pub client_id: ClientId,
    pub client_id_issued_at: i64,
    pub token_endpoint_auth_method: String,
    pub grant_types: Vec<String>,
    pub response_types: Vec<String>,
    pub redirect_uris: Vec<String>,
    pub scope: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_name: Option<String>,
}

/// Pending authorization request awaiting user decision on `/consent`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsentSession {
    pub client: ClientRecord,
    pub redirect_uri: String,
    pub code_challenge: String,
    pub state: Option<String>,
    pub resource: String,
    pub scopes: Vec<Scope>,
    pub cookie_hash: TokenHash,
}

/// Single-use authorization code issued after consent approval.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthCodeRecord {
    pub client_id: ClientId,
    pub grant_id: GrantId,
    pub subject: String,
    pub resource: String,
    pub scopes: Vec<Scope>,
    pub redirect_uri: String,
    pub code_challenge: String,
    pub expires_at: i64,
}

/// Issued access or refresh token record bound to a [`GrantId`] lineage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenRecord {
    pub client_id: ClientId,
    pub grant_id: GrantId,
    pub subject: String,
    pub resource: String,
    pub scopes: Vec<Scope>,
    pub expires_at: i64,
    #[serde(default)]
    pub consumed: bool,
}

/// Outcome of attempting to exchange and rotate a refresh token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefreshOutcome {
    /// Refresh token did not exist or was expired.
    NotFoundOrExpired,
    /// Refresh token belonged to a different `client_id` or `resource`.
    Mismatch,
    /// Requested scope exceeded the original grant's scopes.
    ScopeExceeded,
    /// Previously consumed refresh token was replayed; the entire `grant_id` lineage was revoked.
    ReplayDetected,
    /// Rotation succeeded; returns the newly issued `(access_token_record, granted_scopes)`.
    Rotated(Vec<Scope>),
}

/// Request parameters passed to [`OAuthStore::rotate_refresh`].
#[derive(Debug, Clone)]
pub struct RefreshRotationRequest<'a> {
    pub refresh_hash: &'a TokenHash,
    pub expected_client_id: &'a ClientId,
    pub expected_resource: &'a str,
    pub requested_scopes: Option<Vec<Scope>>,
    pub new_access_hash: &'a TokenHash,
    pub access_ttl_secs: i64,
    pub new_refresh_hash: &'a TokenHash,
    pub refresh_ttl_secs: i64,
}

/// Async persistence abstraction for Remote MCP OAuth 2.1 state.
pub trait OAuthStore: Send + Sync + 'static {
    fn save_client<'a>(
        &'a self,
        client: ClientRecord,
        ttl_secs: i64,
        max_clients: usize,
    ) -> StoreFuture<'a, Result<(), OAuthStoreError>>;

    fn get_client<'a>(
        &'a self,
        client_id: &'a ClientId,
    ) -> StoreFuture<'a, Result<Option<ClientRecord>, OAuthStoreError>>;

    fn save_consent<'a>(
        &'a self,
        nonce_hash: &'a TokenHash,
        session: ConsentSession,
        ttl_secs: i64,
    ) -> StoreFuture<'a, Result<(), OAuthStoreError>>;

    fn get_consent<'a>(
        &'a self,
        nonce_hash: &'a TokenHash,
    ) -> StoreFuture<'a, Result<Option<ConsentSession>, OAuthStoreError>>;

    fn take_consent<'a>(
        &'a self,
        nonce_hash: &'a TokenHash,
    ) -> StoreFuture<'a, Result<Option<ConsentSession>, OAuthStoreError>>;

    fn save_code<'a>(
        &'a self,
        code_hash: &'a TokenHash,
        record: AuthCodeRecord,
        ttl_secs: i64,
    ) -> StoreFuture<'a, Result<(), OAuthStoreError>>;

    fn consume_code<'a>(
        &'a self,
        code_hash: &'a TokenHash,
    ) -> StoreFuture<'a, Result<Option<AuthCodeRecord>, OAuthStoreError>>;

    fn save_token_pair<'a>(
        &'a self,
        access_hash: &'a TokenHash,
        access: TokenRecord,
        refresh_hash: &'a TokenHash,
        refresh: TokenRecord,
    ) -> StoreFuture<'a, Result<(), OAuthStoreError>>;

    fn rotate_refresh<'a>(
        &'a self,
        req: RefreshRotationRequest<'a>,
    ) -> StoreFuture<'a, Result<RefreshOutcome, OAuthStoreError>>;

    fn get_access_token<'a>(
        &'a self,
        access_hash: &'a TokenHash,
    ) -> StoreFuture<'a, Result<Option<TokenRecord>, OAuthStoreError>>;

    fn revoke_by_token<'a>(
        &'a self,
        client_id: &'a ClientId,
        token_hash: &'a TokenHash,
    ) -> StoreFuture<'a, Result<bool, OAuthStoreError>>;
}

#[derive(Debug, Clone)]
struct Expiring<T> {
    value: T,
    expires_at: i64,
}

#[derive(Debug, Default)]
struct MemoryInner {
    clients: HashMap<ClientId, Expiring<ClientRecord>>,
    consents: HashMap<TokenHash, Expiring<ConsentSession>>,
    codes: HashMap<TokenHash, Expiring<AuthCodeRecord>>,
    access_tokens: HashMap<TokenHash, TokenRecord>,
    refresh_tokens: HashMap<TokenHash, TokenRecord>,
}

/// Default thread-safe in-memory [`OAuthStore`] implementation.
#[derive(Debug, Default)]
pub struct InMemoryOAuthStore {
    inner: RwLock<MemoryInner>,
}

impl InMemoryOAuthStore {
    /// Construct an empty [`InMemoryOAuthStore`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn now() -> i64 {
        unix_timestamp_secs()
    }

    fn write_guard(&self) -> std::sync::RwLockWriteGuard<'_, MemoryInner> {
        self.inner
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn read_guard(&self) -> std::sync::RwLockReadGuard<'_, MemoryInner> {
        self.inner
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn revoke_grant_lineage(state: &mut MemoryInner, grant_id: &GrantId) {
        state
            .access_tokens
            .retain(|_, tok| &tok.grant_id != grant_id);
        for tok in state.refresh_tokens.values_mut() {
            if &tok.grant_id == grant_id {
                tok.consumed = true;
            }
        }
    }
}

impl OAuthStore for InMemoryOAuthStore {
    fn save_client<'a>(
        &'a self,
        client: ClientRecord,
        ttl_secs: i64,
        max_clients: usize,
    ) -> StoreFuture<'a, Result<(), OAuthStoreError>> {
        Box::pin(async move {
            let now = Self::now();
            let mut st = self.write_guard();
            st.clients.retain(|_, item| item.expires_at > now);
            if st.clients.len() >= max_clients {
                let mut oldest: Vec<(ClientId, i64)> = st
                    .clients
                    .iter()
                    .map(|(k, v)| (k.clone(), v.expires_at))
                    .collect();
                oldest.sort_by_key(|(_, exp)| *exp);
                for (key, _) in oldest.into_iter().take(16) {
                    st.clients.remove(&key);
                }
            }
            st.clients.insert(
                client.client_id.clone(),
                Expiring {
                    value: client,
                    expires_at: now.saturating_add(ttl_secs),
                },
            );
            Ok(())
        })
    }

    fn get_client<'a>(
        &'a self,
        client_id: &'a ClientId,
    ) -> StoreFuture<'a, Result<Option<ClientRecord>, OAuthStoreError>> {
        Box::pin(async move {
            let now = Self::now();
            let st = self.read_guard();
            Ok(st
                .clients
                .get(client_id)
                .filter(|item| item.expires_at > now)
                .map(|item| item.value.clone()))
        })
    }

    fn save_consent<'a>(
        &'a self,
        nonce_hash: &'a TokenHash,
        session: ConsentSession,
        ttl_secs: i64,
    ) -> StoreFuture<'a, Result<(), OAuthStoreError>> {
        Box::pin(async move {
            let now = Self::now();
            let mut st = self.write_guard();
            st.consents.retain(|_, item| item.expires_at > now);
            st.consents.insert(
                nonce_hash.clone(),
                Expiring {
                    value: session,
                    expires_at: now.saturating_add(ttl_secs),
                },
            );
            Ok(())
        })
    }

    fn get_consent<'a>(
        &'a self,
        nonce_hash: &'a TokenHash,
    ) -> StoreFuture<'a, Result<Option<ConsentSession>, OAuthStoreError>> {
        Box::pin(async move {
            let now = Self::now();
            let st = self.read_guard();
            Ok(st
                .consents
                .get(nonce_hash)
                .filter(|item| item.expires_at > now)
                .map(|item| item.value.clone()))
        })
    }

    fn take_consent<'a>(
        &'a self,
        nonce_hash: &'a TokenHash,
    ) -> StoreFuture<'a, Result<Option<ConsentSession>, OAuthStoreError>> {
        Box::pin(async move {
            let now = Self::now();
            let mut st = self.write_guard();
            Ok(st
                .consents
                .remove(nonce_hash)
                .filter(|item| item.expires_at > now)
                .map(|item| item.value))
        })
    }

    fn save_code<'a>(
        &'a self,
        code_hash: &'a TokenHash,
        record: AuthCodeRecord,
        ttl_secs: i64,
    ) -> StoreFuture<'a, Result<(), OAuthStoreError>> {
        Box::pin(async move {
            let now = Self::now();
            let mut st = self.write_guard();
            st.codes.retain(|_, item| item.expires_at > now);
            st.codes.insert(
                code_hash.clone(),
                Expiring {
                    value: record,
                    expires_at: now.saturating_add(ttl_secs),
                },
            );
            Ok(())
        })
    }

    fn consume_code<'a>(
        &'a self,
        code_hash: &'a TokenHash,
    ) -> StoreFuture<'a, Result<Option<AuthCodeRecord>, OAuthStoreError>> {
        Box::pin(async move {
            let now = Self::now();
            let mut st = self.write_guard();
            Ok(st
                .codes
                .remove(code_hash)
                .filter(|item| item.expires_at > now && item.value.expires_at > now)
                .map(|item| item.value))
        })
    }

    fn save_token_pair<'a>(
        &'a self,
        access_hash: &'a TokenHash,
        access: TokenRecord,
        refresh_hash: &'a TokenHash,
        refresh: TokenRecord,
    ) -> StoreFuture<'a, Result<(), OAuthStoreError>> {
        Box::pin(async move {
            let mut st = self.write_guard();
            st.access_tokens.insert(access_hash.clone(), access);
            st.refresh_tokens.insert(refresh_hash.clone(), refresh);
            Ok(())
        })
    }

    fn rotate_refresh<'a>(
        &'a self,
        req: RefreshRotationRequest<'a>,
    ) -> StoreFuture<'a, Result<RefreshOutcome, OAuthStoreError>> {
        Box::pin(async move {
            let now = Self::now();
            let mut st = self.write_guard();
            let Some(existing) = st.refresh_tokens.get(req.refresh_hash).cloned() else {
                return Ok(RefreshOutcome::NotFoundOrExpired);
            };
            if existing.expires_at <= now {
                st.refresh_tokens.remove(req.refresh_hash);
                return Ok(RefreshOutcome::NotFoundOrExpired);
            }
            if &existing.client_id != req.expected_client_id
                || existing.resource != req.expected_resource
            {
                return Ok(RefreshOutcome::Mismatch);
            }
            if existing.consumed {
                Self::revoke_grant_lineage(&mut st, &existing.grant_id);
                return Ok(RefreshOutcome::ReplayDetected);
            }

            let scopes = match req.requested_scopes {
                Some(requested) => {
                    if requested.iter().any(|s| !existing.scopes.contains(s)) {
                        return Ok(RefreshOutcome::ScopeExceeded);
                    }
                    requested
                }
                None => existing.scopes.clone(),
            };

            st.refresh_tokens
                .entry(req.refresh_hash.clone())
                .and_modify(|slot| slot.consumed = true);
            st.access_tokens
                .retain(|_, tok| tok.grant_id != existing.grant_id);

            let new_access = TokenRecord {
                client_id: existing.client_id.clone(),
                grant_id: existing.grant_id.clone(),
                subject: existing.subject.clone(),
                resource: existing.resource.clone(),
                scopes: scopes.clone(),
                expires_at: now.saturating_add(req.access_ttl_secs),
                consumed: false,
            };
            let new_refresh = TokenRecord {
                client_id: existing.client_id,
                grant_id: existing.grant_id,
                subject: existing.subject,
                resource: existing.resource,
                scopes: scopes.clone(),
                expires_at: now.saturating_add(req.refresh_ttl_secs),
                consumed: false,
            };
            st.access_tokens
                .insert(req.new_access_hash.clone(), new_access);
            st.refresh_tokens
                .insert(req.new_refresh_hash.clone(), new_refresh);

            Ok(RefreshOutcome::Rotated(scopes))
        })
    }

    fn get_access_token<'a>(
        &'a self,
        access_hash: &'a TokenHash,
    ) -> StoreFuture<'a, Result<Option<TokenRecord>, OAuthStoreError>> {
        Box::pin(async move {
            let now = Self::now();
            let st = self.read_guard();
            Ok(st
                .access_tokens
                .get(access_hash)
                .filter(|tok| tok.expires_at > now && !tok.consumed)
                .cloned())
        })
    }

    fn revoke_by_token<'a>(
        &'a self,
        client_id: &'a ClientId,
        token_hash: &'a TokenHash,
    ) -> StoreFuture<'a, Result<bool, OAuthStoreError>> {
        Box::pin(async move {
            let mut st = self.write_guard();
            let grant_id = st
                .access_tokens
                .get(token_hash)
                .filter(|t| &t.client_id == client_id)
                .map(|t| t.grant_id.clone())
                .or_else(|| {
                    st.refresh_tokens
                        .get(token_hash)
                        .filter(|t| &t.client_id == client_id)
                        .map(|t| t.grant_id.clone())
                });
            let Some(gid) = grant_id else {
                return Ok(false);
            };
            Self::revoke_grant_lineage(&mut st, &gid);
            Ok(true)
        })
    }
}
