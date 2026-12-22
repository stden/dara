# dara

Modular, composable open-source building blocks for Rust/Axum services, Remote Model Context Protocol (MCP) OAuth 2.1 servers, OpenID Connect login flows, Qdrant RAG pipelines, deterministic multi-target rule engines, `Decimal`-strict Single Source of Truth (SSOT) Typst publishing, and static web GEO/SEO/CSP compliance.

## Packages

| Package | Ecosystem | Description |
| :--- | :--- | :--- |
| [`dara-config`](crates/dara-config) | Rust | Typed environment variable loaders, validated `Port` & `HttpServerConfig`, and optional `.env` support |
| [`dara-crypto`](crates/dara-crypto) | Rust | Constant-time comparison, base64url random tokens, `OpaqueToken` with SHA-256 `TokenHash` storage form, RFC 7636 PKCE `S256`, and HTML escaping |
| [`dara-http-client`](crates/dara-http-client) | Rust | Pooled outbound `reqwest::Client` configuration, `RetryPolicy` (`Retry-After`), bounded byte reader, correlation header helpers, SSRF URL/IP guard (`ssrf`), and SSRF-safe `safe::fetch` for user-supplied URLs (public-address policy, DNS pinning, re-validated redirects, size and time limits) |
| [`dara-google-auth`](crates/dara-google-auth) | Rust | Google service-account OAuth 2.0 JWT bearer flow: JSON key parsing, scoped RS256 assertions, token exchange with OAuth error mapping, and a cached early-refresh `TokenProvider` |
| [`dara-service`](crates/dara-service) | Rust | Axum HTTP bootstrap with graceful `SIGINT`/`SIGTERM` shutdown, `/health`, `/live`, extensible `/readyz`, RFC 9457 `ProblemDetails`, panic containment, request logging, and constant-time `BearerAuth` |
| [`dara-mcp-oauth`](crates/dara-mcp-oauth) | Rust | Remote MCP OAuth 2.1 server for Axum (`/.well-known/*` RFC 8414 & RFC 9728, Dynamic Client Registration, PKCE `S256`, HTML consent, refresh rotation + replay lineage revocation, `InMemoryOAuthStore` / `sqlx-postgres`, popup CORS/COOP/CORP headers, and `WriteGuard`) |
| [`dara-mcp-server`](crates/dara-mcp-server) | Rust | Stateless Streamable HTTP MCP JSON-RPC 2.0 server (`initialize`, `tools/*`, `resources/*`, `prompts/*`, batch dispatch, `/mcp/status`, `/.well-known/mcp.json`) |
| [`dara-rate-limit`](crates/dara-rate-limit) | Rust | Bounded-memory GCRA rate limiter, trusted-proxy client IP extractor, `/64` IPv6 grouping, and Axum `429` ProblemDetails middleware |
| [`dara-notify`](crates/dara-notify) | Rust | Async `Notifier` trait, Telegram Bot API (`HTML`/plain chunking), HMAC-SHA256 webhooks, Resend email API, `InMemoryNotifier`, and bounded `FanoutDispatcher` with retries |
| [`dara-oidc`](crates/dara-oidc) | Rust | OIDC / OAuth 2.0 browser login module for Axum (Google preset + custom endpoints, PKCE + CSRF state cookies, JWKS verification, signed sessions, `CurrentUser` / `OptionalUser`) |
| [`dara-rag`](crates/dara-rag) | Rust | Structural Markdown/text chunker, `OpenAiEmbedder` & `OllamaEmbedder`, deterministic UUID v5 point IDs, and idempotent Qdrant REST indexing & search |
| [`dara-linear`](crates/dara-linear) | Rust | Typed async GraphQL client for the Linear API with `429` retry handling |
| [`dara-gsheets`](crates/dara-gsheets) | Rust | Typed async Google Sheets v4 client with service-account authentication (via `dara-google-auth`), range reads, and batch updates |
| [`dara-gsc`](crates/dara-gsc) | Rust | Typed async Google Search Console client: Search Analytics (filters, `dataState`, `startRow` paging), URL Inspection, sitemaps, and sites |
| [`dara-rules-dsl`](crates/dara-rules-dsl) | Rust | Safe53 deterministic JSON formula and tier-table DSL with golden example verification and pure Rust / JS (ESM) / Kotlin code generation |
| [`dara-bdd`](crates/dara-bdd) | Rust | Cross-crate Cucumber BDD specification suite covering health probes, auth, MCP OAuth 2.1, RAG, and Rules DSL |
| [`dara-typ2docx`](crates/dara-typ2docx) | Rust | Typst-to-Word compiler with editable equations, tables, and figures |
| [`dara-auth-jwt`](crates/dara-auth-jwt) | Rust | HS256 JWT access/refresh tokens, Axum Bearer extractors (`AuthUser`, `OptionalAuthUser`), and constant-time Telegram Login Widget HMAC-SHA256 verification |
| [`dara-sanitize`](crates/dara-sanitize) | Rust | HTML escaping, script-safe JSON-LD serialization, strict HTTPS/`href` validation, SQL `LIKE` escaping, and raster image magic-byte sniffing |
| [`dara-llm`](crates/dara-llm) | Rust | Unified async chat client for Ollama and OpenAI-compatible APIs with token usage tracking and ordered fallback routing |
| [`dara-seo-audit`](crates/dara-seo-audit) | Rust | Zero-network technical SEO/GEO parsers and auditors for `robots.txt` (with AI crawler checks), `sitemap.xml`, `llms.txt`, and HTML metadata |
| [`dara-seo`](crates/dara-seo) | Rust | Offline SEO/GEO parsing primitives: page facts (title, meta, canonical, `hreflang`, headings, links, images, JSON-LD `@graph` types, Open Graph / Twitter), RFC 9309 `robots.txt` decisions, XML sitemaps, `llms.txt`, and a registry of documented search/AI crawlers |
| [`python/dara-ssot`](python/dara-ssot) | Python 3.11+ | `Decimal`-only SSOT registry emitting `ssot.json`, `ssot.typ`, dependency-free vector SVG charts, and `--check` drift & currency-leak verification |
| [`typst/dara-dsl`](typst/dara-dsl) | Typst | Reusable Typst components (`metric-card`, `metric-grid`, `data-table`, `callout`, `process-flow`) paired with `dara-ssot` |
| [`packages/dara-geo-lint`](packages/dara-geo-lint) | Node 22+ ESM | Zero-dependency generator and linter for `llms.txt` (GEO), `sitemap.xml` (with hreflang `xhtml:link` alternates), `robots.txt`, `.well-known/mcp.json`, strict CSP HTML, and `perf-budget`, plus script-safe JSON-LD serialization, schema.org builders, and hreflang alternates |
| [`packages/dara-seo-schema`](packages/dara-seo-schema) | Node 22+ ESM | Zero-dependency script-safe Schema.org JSON-LD builders, canonical URL normalizer, and `hreflang` link generator |
| [`packages/dara-i18n`](packages/dara-i18n) | Node 22+ ESM | Zero-dependency multilingual locale helpers, Svelte-compatible reactive locale store, and locale completeness auditor |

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
    )?
    .with_consent_secret("change-me-in-production")?;
    let oauth_state = Arc::new(McpOAuthState::try_new(
        oauth_cfg,
        Arc::new(InMemoryOAuthStore::new()),
    )?);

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

The same package exports frontend SEO helpers: `serializeJsonLd` / `renderJsonLdScript`, schema.org builders (`organization`, `localBusiness`, `breadcrumbList`, `faqPage`, `webSite`, `jsonLdGraph`), and `buildAlternates` for hreflang links and sitemap alternates. See the [package README](packages/dara-geo-lint/README.md).

## Quality Gates, Coverage, BDD & Benchmarks

All packages enforce **100% test coverage**, Gherkin/BDD feature scenarios, static linters, and microbenchmarks via [`scripts/lint.sh`](scripts/lint.sh):

```bash
./scripts/lint.sh
```

- **Rust**: `cargo fmt`, `cargo clippy -D warnings`, `cargo test --workspace --all-features`, Cucumber BDD (`cargo test -p dara-bdd`), Criterion benchmarks (`cargo bench --workspace --no-run`), `cargo deny check`, and `cargo llvm-cov --workspace --all-features --exclude dara-bdd --fail-under-lines 100 --fail-under-functions 100 --fail-under-regions 100`.
- **Python**: `ruff check`, `ruff format --check`, `mypy --strict`, `pytest-bdd` + `pytest --cov=dara_ssot --cov-branch --cov-fail-under=100`, and `python benchmarks/bench_ssot.py`.
- **Node**: `eslint`, `node --test --experimental-test-coverage --test-coverage-lines=100 --test-coverage-branches=100 --test-coverage-functions=100`, BDD scenario tests, and `node benchmarks/bench-geo-lint.mjs`.

## Contributing & AI Agent Guidelines

See [`AGENTS.md`](AGENTS.md) for architecture boundaries, coding standards (Rust toolchain requirements, `#![forbid(unsafe_code)]`, strict `Decimal` precision, hermetic testing), the Zero-PII open-source policy, and the full verification command matrix.

## License

Licensed under either of

- Apache License, Version 2.0 ([`LICENSE-APACHE`](LICENSE-APACHE) or <http://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([`LICENSE-MIT`](LICENSE-MIT) or <http://opensource.org/licenses/MIT>)

at your option.
