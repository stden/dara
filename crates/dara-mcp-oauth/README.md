# dara-mcp-oauth

Remote Model Context Protocol (MCP) OAuth 2.1 authorization server and mutating-tool guard for Axum:

- **Discovery**: `/.well-known/oauth-authorization-server` (RFC 8414), `/.well-known/openid-configuration`, and `/.well-known/oauth-protected-resource` (RFC 9728, including `/mcp` subpaths)
- **Dynamic Client Registration**: `POST /register` for public PKCE clients
- **PKCE `S256` Authorization & Consent**: `GET /authorize` and `GET/POST /consent` with HTML escaping, CSRF cookie binding, and strict `Origin` checks
- **Token Exchange, Rotation & Replay Detection**: `POST /token` and `POST /revoke` with refresh-token lineage revocation on reuse
- **Pluggable Storage**: `OAuthStore` trait with `InMemoryOAuthStore` by default and optional `PostgresOAuthStore` (`features = ["sqlx-postgres"]`)
- **Popup-Safe Headers**: CORS + `Cross-Origin-Opener-Policy: unsafe-none` + `Cross-Origin-Resource-Policy: cross-origin` + MCP session headers
- **`WriteGuard`**: Explicit confirmation check (`confirmed = true`) and sliding-window rate limiter for mutating MCP tools

## Example

```rust
use std::sync::Arc;
use axum::{routing::post, Json, Router};
use dara_mcp_oauth::{
    InMemoryOAuthStore, McpOAuthConfig, McpOAuthState, McpPrincipal, Scope, oauth_router,
};

let config = McpOAuthConfig::try_new(
    "https://auth.example.test",
    "https://auth.example.test/mcp",
    "Acme Workspace MCP",
    vec![Scope::try_new("mcp:read")?, Scope::try_new("mcp:write")?],
)?
.with_consent_secret("synthetic-operator-passphrase")?;

let state = Arc::new(McpOAuthState::try_new(config, Arc::new(InMemoryOAuthStore::default()))?);

let app: Router = Router::new()
    .merge(oauth_router(state.clone()))
    .route(
        "/mcp",
        post(|principal: McpPrincipal| async move {
            Json(serde_json::json!({ "client_id": principal.client_id }))
        }),
    )
    .with_state(state);
# let _ = app;
# Ok::<(), dara_mcp_oauth::OAuthConfigError>(())
```
