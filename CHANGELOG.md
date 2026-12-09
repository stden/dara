# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- **`dara-mcp-server`**: Stateless Streamable HTTP Model Context Protocol (MCP) JSON-RPC 2.0 server router and trait-based registry (`McpTool`, `McpResource`, `McpPrompt`, batch dispatch, `/mcp/status`, `/.well-known/mcp.json`).
- **`dara-rate-limit`**: Bounded-memory amortized O(1) GCRA rate limiter, trusted-proxy client IP extraction, and Axum `429` ProblemDetails middleware.
- **`dara-notify`**: Async notification delivery toolkit (`Notifier`, Telegram Bot API with HTML escaping/chunking, HMAC-SHA256 webhooks, `InMemoryNotifier`, and bounded `FanoutDispatcher` with retries).
- **`dara-typ2docx`**: Typst-to-DOCX compiler with editable OMML equations, tables, and figures.

## [0.1.0] - 2026-12-09

### Added

- **`dara-config`**: Typed environment configuration loader, validated `HttpServerConfig`, and optional `.env` support.
- **`dara-service`**: Axum HTTP bootstrap with graceful `SIGINT`/`SIGTERM` shutdown, `/health`, `/live`, `/readyz` dependency checks, RFC 9457 `ProblemDetails` (`application/problem+json`), panic recovery, structured request logging, and constant-time `BearerAuth`.
- **`dara-mcp-oauth`**: Remote MCP OAuth 2.1 authorization server for Axum (`/.well-known/*` RFC 8414 & RFC 9728, Dynamic Client Registration, PKCE `S256`, HTML consent flow, refresh token rotation with replay family revocation, `OAuthStore` trait with `InMemoryOAuthStore` and optional `sqlx-postgres`, `McpPrincipal` extractor, popup-safe CORS/COOP/CORP/CSP headers, and `WriteGuard` confirmation + sliding-window rate limiter).
- **`dara-oidc`**: OIDC / OAuth2 login module for Axum with Google OIDC preset, custom `OidcEndpoints`, HttpOnly/SameSite state cookies, signed session tokens, and `CurrentUser` / `OptionalUser` extractors.
- **`dara-rag`**: Markdown/text structural chunker with header preservation and overlap, `Embedder` trait (OpenAI-compatible and Ollama HTTP backends), deterministic UUID v5 point IDs, and idempotent Qdrant indexing + semantic search client.
- **`dara-linear`**: Typed async Linear GraphQL API client.
- **`dara-gsheets`**: Typed async Google Sheets v4 API client with service-account JWT exchange, range reads, and batch updates.
- **`dara-rules-dsl`**: Deterministic JSON formula and lookup-table DSL with built-in test-case validator and pure code generation for Rust, JavaScript (ESM), and Kotlin.
- **`python/dara-ssot`**: `Decimal`-only Single Source of Truth registry emitting JSON, Typst definitions, dependency-free vector SVG charts, and strict `--check` drift & currency-leakage validation.
- **`typst/dara-dsl`**: Reusable Typst components (metric cards, data tables, callout blocks) and synthetic `Acme Corp` example report.
- **`packages/dara-geo-lint`**: Node 22+ ESM toolkit and CLI for generating and validating `llms.txt`, `sitemap.xml`, `robots.txt`, `.well-known/mcp.json`, strict CSP HTML compliance, and static asset performance budgets.
