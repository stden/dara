# dara

Modular, composable open-source building blocks for Rust/Axum services, Remote Model Context Protocol (MCP) OAuth 2.1 servers, OpenID Connect login flows, Qdrant RAG pipelines, deterministic multi-target rule engines, `Decimal`-strict Single Source of Truth (SSOT) Typst publishing, and static web GEO/SEO/CSP compliance.

## Packages

| Package | Ecosystem | Description |
| :--- | :--- | :--- |
| [`dara-config`](crates/dara-config) | Rust | Typed environment variable loaders, validated `Port` & `HttpServerConfig`, and optional `.env` support |
| [`dara-service`](crates/dara-service) | Rust | Axum HTTP bootstrap with graceful `SIGINT`/`SIGTERM` shutdown, `/health`, `/live`, extensible `/readyz`, RFC 9457 `ProblemDetails`, panic containment, request logging, and constant-time `BearerAuth` |
| [`dara-mcp-oauth`](crates/dara-mcp-oauth) | Rust | Remote MCP OAuth 2.1 server for Axum (`/.well-known/*` RFC 8414 & RFC 9728, Dynamic Client Registration, PKCE `S256`, HTML consent, refresh rotation + replay lineage revocation, `InMemoryOAuthStore` / `sqlx-postgres`, popup CORS/COOP/CORP headers, and `WriteGuard`) |
| [`dara-oidc`](crates/dara-oidc) | Rust | OIDC / OAuth 2.0 browser login module for Axum (Google preset + custom endpoints, PKCE + CSRF state cookies, JWKS verification, signed sessions, `CurrentUser` / `OptionalUser`) |
| [`dara-rag`](crates/dara-rag) | Rust | Structural Markdown/text chunker, `OpenAiEmbedder` & `OllamaEmbedder`, deterministic UUID v5 point IDs, and idempotent Qdrant REST indexing & search |
| [`dara-linear`](crates/dara-linear) | Rust | Typed async GraphQL client for the Linear API with `429` retry handling |
| [`dara-gsheets`](crates/dara-gsheets) | Rust | Typed async Google Sheets v4 client with service-account JWT assertion exchange, token caching, range reads, and batch updates |
| [`dara-rules-dsl`](crates/dara-rules-dsl) | Rust | Safe53 deterministic JSON formula and tier-table DSL with golden example verification and pure Rust / JS (ESM) / Kotlin code generation |
| [`python/dara-ssot`](python/dara-ssot) | Python 3.11+ | `Decimal`-only SSOT registry emitting `ssot.json`, `ssot.typ`, dependency-free vector SVG charts, and `--check` drift & currency-leak verification |
| [`typst/dara-dsl`](typst/dara-dsl) | Typst | Reusable Typst components (`metric-card`, `metric-grid`, `data-table`, `callout`, `process-flow`) paired with `dara-ssot` |
| [`packages/dara-geo-lint`](packages/dara-geo-lint) | Node 22+ ESM | Zero-dependency generator and linter for `llms.txt` (GEO), `sitemap.xml`, `robots.txt`, `.well-known/mcp.json`, strict CSP HTML, and `perf-budget` |

## Quick Start

### Depend on Individual Rust Crates

Every Rust crate is narrow and orthogonal so you only compile the dependencies you use.

Via Git tag:

```toml
[dependencies]
dara-config = { git = "https://github.com/stden/dara.git", tag = "v0.1.0" }
dara-service = { git = "https://github.com/stden/dara.git", tag = "v0.1.0" }
dara-mcp-oauth = { git = "https://github.com/stden/dara.git", tag = "v0.1.0", features = ["sqlx-postgres"] }
```

Or via `crates.io`:

```toml
[dependencies]
dara-config = "0.1"
dara-service = "0.1"
dara-mcp-oauth = "0.1"
```

### Example: Axum Service + Remote MCP OAuth 2.1

```rust,no_run
use std::sync::Arc;
use axum::{routing::post, Json, Router};
use dara_config::HttpServerConfig;
use dara_mcp_oauth::{
    InMemoryOAuthStore, McpOAuthConfig, McpOAuthState, McpPrincipal, Scope, oauth_router,
};
use dara_service::{catch_panic_layer, init_tracing, probes_router, serve, HttpBind, ReadinessRegistry};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    init_tracing();

    let server_cfg = HttpServerConfig::from_env()?;
    let oauth_cfg = McpOAuthConfig::try_new(
        "https://auth.example.test",
        "https://auth.example.test/mcp",
        "Acme Workspace MCP",
        vec![Scope::try_new("mcp:read")?, Scope::try_new("mcp:write")?],
    )?;
    let oauth_state = Arc::new(McpOAuthState::new(
        oauth_cfg,
        Arc::new(InMemoryOAuthStore::new()),
    ));

    let readiness = ReadinessRegistry::new("acme-mcp")
        .with_critical_check("oauth_store", || async { true });

    let app = Router::new()
        .merge(probes_router(readiness))
        .merge(oauth_router(oauth_state.clone()))
        .route(
            "/mcp",
            post(|principal: McpPrincipal| async move {
                Json(serde_json::json!({ "client_id": principal.client_id }))
            }),
        )
        .layer(catch_panic_layer())
        .with_state(oauth_state);

    serve(app, &HttpBind::from(server_cfg)).await?;
    Ok(())
}
```

### Python `Decimal` SSOT & Typst

```bash
uv run --directory python/dara-ssot dara-ssot \
  --registry examples/acme_registry.py \
  --out-dir ../../typst/dara-dsl/examples/generated \
  --scan ../../typst/dara-dsl \
  --check
```

### Node GEO / CSP / Performance Budget Linter

```bash
node packages/dara-geo-lint/bin/dara-geo-lint.mjs audit ./dist --require-mcp
```

## Contributing & AI Agent Guidelines

See [`AGENTS.md`](AGENTS.md) for architecture boundaries, coding standards (MSRV `1.85`, `#![forbid(unsafe_code)]`, strict `Decimal` precision, hermetic testing), the Zero-PII open-source policy, and the full verification command matrix.

## License

Licensed under either of

- Apache License, Version 2.0 ([`LICENSE-APACHE`](LICENSE-APACHE) or <http://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([`LICENSE-MIT`](LICENSE-MIT) or <http://opensource.org/licenses/MIT>)

at your option.
