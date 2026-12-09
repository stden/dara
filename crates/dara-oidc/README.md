# dara-oidc

OpenID Connect (OIDC) and OAuth 2.0 browser login module for Axum:

- Default **Google OIDC** preset (`OidcEndpoints::google()`) plus arbitrary `OidcEndpoints` for other providers or `wiremock` integration tests
- Signed `HttpOnly; SameSite=Lax` login-attempt state cookies binding CSRF `state`, OIDC `nonce`, and PKCE `S256` `code_verifier`
- Remote JWKS fetching with in-memory TTL caching and refresh cooldown
- Signed session JWT cookies (`CurrentUser` and `OptionalUser` Axum extractors)

## Example

```rust
use std::sync::Arc;
use axum::{routing::get, Json, Router};
use dara_oidc::{CurrentUser, OidcConfig, OidcEndpoints, OidcState, oidc_router, oidc_session_middleware};

let config = OidcConfig::new(
    "acme-web-client-id",
    "synthetic-client-secret",
    "https://accounts.google.com",
    "https://app.example.com/auth/callback",
    b"synthetic-32-byte-session-signing-key!!",
    OidcEndpoints::google(),
);
let state = Arc::new(OidcState::try_new(config)?);

let app: Router = Router::new()
    .merge(oidc_router(state.clone()))
    .route("/profile", get(|CurrentUser(user): CurrentUser| async move { Json(user) }))
    .layer(axum::middleware::from_fn_with_state(state.clone(), oidc_session_middleware))
    .with_state(state);
# let _ = app;
# Ok::<(), dara_oidc::OidcError>(())
```
