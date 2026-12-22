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
- **`dara-crypto`**: Foundation crate with constant-time `ct_eq` / `ct_eq_str`, fallible base64url `random_token` / `random_token_with`, `OpaqueToken` issuing a plaintext plus SHA-256 `TokenHash` (hex storage form, constant-time `verify`), RFC 7636 `pkce` helpers, and `escape_html`.
- **`dara-http-client`**: `safe` module for SSRF-safe fetching of user-supplied URLs: `is_public_ip` (IPv4/IPv6 special-purpose blocks, IPv4-mapped/compatible, NAT64, 6to4), `is_blocked_hostname`, `validate_url` / `validate_public_url`, `resolve_public`, and `fetch` / `fetch_public` with DNS-pinned connections, per-hop redirect re-validation, credential stripping on cross-origin redirects, and `Limits` (body cap with reject or truncate, redirect count, connect and overall timeouts). `AddressPolicy::PublicOnly` is the default; `AddressPolicy::AllowLoopback` is for tests.
- **`dara-google-auth`**: Foundation crate for the Google service-account OAuth 2.0 JWT bearer flow: `ServiceAccountKey` (`from_json_str`, `from_file`, `with_token_uri`), scoped one-hour assertions, `exchange_token` with OAuth error-body mapping, and a cloneable `TokenProvider` with single-flight exchange, early refresh (`DEFAULT_REFRESH_MARGIN`), and `invalidate()`.
- **`dara-gsc`**: Typed async Google Search Console client: `searchAnalytics.query` (dimensions, dimension filter groups, `type`, `dataState`, `aggregationType`, `rowLimit`, `startRow`) with the `query_search_analytics_all` paging helper, `urlInspection.index.inspect`, sitemaps list/get/submit/delete, sites list, and `GscError::Api` mapped from Google error envelopes.
- **`dara-seo`**: Pure, offline SEO/GEO parsing primitives: `parse_page` page facts (title, meta description/robots/viewport/charset, `<html lang>`, canonicals, `hreflang`, favicon, headings, links with internal/external scope, images with `alt` presence, JSON-LD blocks with `@graph`-aware `@type` flattening, Open Graph and Twitter card meta, visible word count) with `PageLimits` bounds; RFC 9309 `robots.txt` parsing with product-token group selection, longest-match `Allow`/`Disallow` precedence, `*`/`$` wildcards, percent-encoding normalisation, `Sitemap` and `Crawl-delay`; `urlset`/`sitemapindex` parsing with `SitemapLimits`; `llms.txt` parsing; and a `KnownBot` registry of crawlers with operator-documented tokens.
- **`dara-geo-lint`**: `serializeJsonLd` and `renderJsonLdScript` for JSON that is safe inside `<script type="application/ld+json">` (escapes `<`, `>`, `&`, U+2028, U+2029; rejects non-object roots, BigInt, cycles, and non-finite numbers).
- **`dara-geo-lint`**: schema.org JSON-LD builders returning plain objects: `organization`, `localBusiness` (requires `telephone` and a postal `address`; validates `geo` and `openingHours`), `breadcrumbList`, `faqPage`, `webSite`, and `jsonLdGraph` to merge nodes under one `@context`.
- **`dara-geo-lint`**: `buildAlternates` for hreflang alternates with `x-default`, a default "unprefixed default locale" path scheme, and a custom `localePath` hook (paths or per-locale domains).

### Changed

- **`dara-oidc`**, **`dara-mcp-oauth`**, **`dara-service`**: constant-time comparison, PKCE `S256`, token hashing, and HTML escaping now delegate to `dara-crypto`; the existing public functions keep their names and signatures as re-exports or thin wrappers.
- **`dara-gsheets`**: Service-account authentication now comes from `dara-google-auth`. `dara_gsheets::auth` re-exports `AccessToken`, `AssertionKey`, `OAuthScope`, `ServiceAccountKey`, and the scope constants; `AuthConfig` and `SheetsError` are unchanged, and the new re-export `GoogleAuthError` converts into `SheetsError` with `?`. Source-level change: `ServiceAccountKey::from_json_str` and `build_jwt_assertion` now return `GoogleAuthError` instead of `SheetsError`.
- **`dara-geo-lint`**: `generateSitemapXml` entries accept `alternates` (emitted as `<xhtml:link rel="alternate">`, declaring the `xhtml` namespace only when used) and a `Date` `lastmod` (UTC, second precision). Output for existing inputs is unchanged.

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
