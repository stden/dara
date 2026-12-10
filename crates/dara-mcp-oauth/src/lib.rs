#![forbid(unsafe_code)]
//! Remote MCP OAuth 2.1 authorization server, popup-safe headers, [`McpPrincipal`]
//! extractor, and [`WriteGuard`] for Axum services.

pub mod config;
pub mod crypto;
pub mod handlers;
pub mod headers;
#[cfg(feature = "sqlx-postgres")]
pub mod postgres;
pub mod principal;
pub mod store;
pub mod write_guard;

pub use config::{
    ClientId, ConsentAuth, ConsentDecision, ConsentSubject, GrantId, GrantType, McpOAuthConfig,
    OAuthConfigError, OAuthErrorCode, Scope, SecretPassphrase, TokenHash,
};
pub use crypto::{
    compute_s256_challenge, escape_html, generate_opaque_token, hash_secret, is_valid_redirect_uri,
    is_valid_s256_challenge, secrets_equal, verify_pkce_s256,
};
pub use handlers::{oauth_router, McpOAuthState};
pub use headers::{apply_mcp_cors_headers, apply_popup_security_headers, mcp_popup_headers};
#[cfg(feature = "sqlx-postgres")]
pub use postgres::{PostgresOAuthStore, POSTGRES_SCHEMA_SQL};
pub use principal::{require_mcp_auth, McpAuthRejection, McpPrincipal};
pub use store::{
    AuthCodeRecord, ClientRecord, ConsentSession, InMemoryOAuthStore, OAuthStore, OAuthStoreError,
    RefreshOutcome, RefreshRotationRequest, StoreFuture, TokenRecord,
};
pub use write_guard::{KeyedWriteGuard, WriteGuard, WriteGuardConfig, WriteGuardError};
