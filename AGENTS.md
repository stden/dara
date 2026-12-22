# AGENTS.md

Canonical engineering contract for all AI coding agents (Claude Code, OpenAI Codex, Gemini, Antigravity, Cursor, GitHub Copilot) and human contributors working in the `dara` repository.

Do not create competing root instruction files (`CLAUDE.md`, `GEMINI.md`, `CODEX.md`). Keep this file as the single source of truth.

---

## 1. Purpose & Scope

`dara` is a modular, public open-source polyglot toolkit providing focused building blocks for production web services, Model Context Protocol (MCP) servers, AI retrieval pipelines, deterministic rule engines, Single Source of Truth (SSOT) financial/metric documents, and static web compliance:

<<<<<<< ours
- **Rust / Axum services**: typed environment configuration, HTTP server bootstrap, health/readiness probes, RFC 9457 `ProblemDetails`, constant-time Bearer authentication, OIDC login flows, Remote MCP OAuth 2.1 with PKCE `S256` and write-tool guards, shared security primitives (constant-time comparison, hashed opaque tokens, PKCE), and SSRF-safe fetching of user-supplied URLs.
- **AI & external integrations**: structural Markdown chunking, OpenAI/Ollama embeddings, idempotent Qdrant indexing, Linear GraphQL client, and Google Sheets v4 client.
=======
- **Rust / Axum services**: typed environment configuration, HTTP server bootstrap, health/readiness probes, RFC 9457 `ProblemDetails`, constant-time Bearer authentication, OIDC login flows, and Remote MCP OAuth 2.1 with PKCE `S256` and write-tool guards.
- **AI & external integrations**: structural Markdown chunking, OpenAI/Ollama embeddings, idempotent Qdrant indexing, Linear GraphQL client, Google Sheets v4 and Search Console clients, and a shared Google service-account OAuth 2.0 flow.
>>>>>>> theirs
- **Deterministic Rules DSL**: pure JSON expression/table engine compiling to Rust, JavaScript (ESM), and Kotlin with embedded test-suite verification.
- **Decimal SSOT & Typst publishing**: `Decimal`-only Python SSOT registry emitting JSON, Typst variables, and pure SVG charts alongside reusable Typst layout components.
- **Web GEO / SEO / CSP & budget linting**: Node 22+ ESM generator and validator for `llms.txt`, `sitemap.xml` (with hreflang alternates), `robots.txt`, `.well-known/mcp.json`, strict CSP HTML checks, and asset size budgets, plus script-safe JSON-LD serialization, schema.org builders, and hreflang alternates.

---

## 2. Repository Map & Layer Boundaries

| Package | Language | Purpose | Allowed Internal Dependencies |
| :--- | :--- | :--- | :--- |
| `crates/dara-config` | Rust | Typed environment variable parsing, port/bind validation (`HttpServerConfig`), `.env` loader | None (foundation crate) |
| `crates/dara-crypto` | Rust | Constant-time `ct_eq`, base64url `random_token`, `OpaqueToken` + SHA-256 `TokenHash`, RFC 7636 `pkce`, `escape_html` | None (foundation crate) |
| `crates/dara-http-client` | Rust | Shared outbound `HttpClientConfig`, `RetryPolicy`, `Retry-After` parser, bounded response reader, correlation header helpers, SSRF URL/IP guard (`ssrf`), and SSRF-safe `safe::fetch` (public-address policy, pinned DNS, re-validated redirects) | None (foundation crate) |
| `crates/dara-google-auth` | Rust | Google service-account OAuth 2.0 JWT bearer flow: key parsing, scoped assertions, token exchange, and cached early-refresh `TokenProvider` | None (foundation crate) |
| `crates/dara-service` | Rust | Axum HTTP bootstrap, graceful shutdown, `/health`, `/live`, `/readyz`, RFC 9457 `ProblemDetails`, panic handler, request logging, `BearerAuth` | `dara-config`, `dara-crypto` |
| `crates/dara-mcp-oauth` | Rust | Remote MCP OAuth 2.1 + PKCE `S256` + DCR + `.well-known` + `OAuthStore` (`InMemoryOAuthStore`, optional `sqlx-postgres`) + `WriteGuard` | `dara-crypto` (and optionally `dara-config`) |
| `crates/dara-mcp-server` | Rust | Stateless Streamable HTTP MCP JSON-RPC 2.0 server (`initialize`, `tools/*`, `resources/*`, `prompts/*`, batch, `/.well-known/mcp.json`) | None (composable with `dara-mcp-oauth`) |
| `crates/dara-rate-limit` | Rust | Bounded-memory GCRA `KeyedRateLimiter` / `IpRateLimiter`, trusted-proxy IP extraction, and Axum `429` middleware | None |
| `crates/dara-notify` | Rust | Async `Notifier` trait, Telegram Bot API, HMAC-SHA256 webhooks, Resend email API, `InMemoryNotifier`, and bounded `FanoutDispatcher` | None |
| `crates/dara-oidc` | Rust | OIDC / OAuth2 login flow for Axum (Google preset + custom endpoints), state cookies, signed sessions, `CurrentUser` / `OptionalUser` | `dara-crypto` (and optionally `dara-config`) |
| `crates/dara-rag` | Rust | Markdown/text chunker, `Embedder` trait (OpenAI & Ollama), deterministic UUID v5 point IDs, idempotent Qdrant indexing & search | None |
| `crates/dara-linear` | Rust | Typed async client for the Linear GraphQL API | None |
| `crates/dara-gsheets` | Rust | Typed async client for the Google Sheets v4 API (read, `batchUpdate`; service-account auth from `dara-google-auth`) | `dara-google-auth` |
| `crates/dara-gsc` | Rust | Typed async client for the Google Search Console API (Search Analytics with pagination, URL Inspection, sitemaps, sites) | `dara-google-auth` |
| `crates/dara-rules-dsl` | Rust | Deterministic JSON rules/formula DSL evaluator, test validator, and Rust / JS (ESM) / Kotlin code generator | None |
| `crates/dara-typ2docx` | Rust | Typst-to-DOCX compiler with editable OMML equations, tables, and figures | None |
| `crates/dara-auth-jwt` | Rust | HS256 JWT access/refresh tokens, Axum Bearer extractors, and Telegram Login Widget HMAC-SHA256 verification | None |
| `crates/dara-sanitize` | Rust | HTML escaping, script-safe JSON-LD serialization, strict URL/`href` validation, SQL `LIKE` escaping, and image magic-byte sniffing | None |
| `crates/dara-llm` | Rust | Unified async chat client for Ollama and OpenAI-compatible APIs with token usage tracking and fallback routing | None |
| `crates/dara-seo-audit` | Rust | Deterministic parsers and auditors for `robots.txt` (AI crawlers), `sitemap.xml`, `llms.txt`, and HTML SEO metadata | None |
| `crates/dara-seo` | Rust | Offline SEO/GEO parsing: page facts (meta, canonical, `hreflang`, headings, links, images, JSON-LD, Open Graph), RFC 9309 `robots.txt`, XML sitemaps, `llms.txt`, and a documented crawler registry | None |
| `crates/dara-bdd` | Rust | Cross-crate Cucumber BDD suite (features + integration steps; `publish = false`) | Workspace crates (`dev-dependencies`) |
| `python/dara-ssot` | Python 3.11+ | `Decimal`-strict SSOT registry emitting `ssot.json`, `ssot.typ`, dependency-free SVG charts, and `--check` drift/currency linter | Standalone (`stdlib` + `uv` dev tools) |
| `typst/dara-dsl` | Typst | Reusable Typst document macros (cards, tables, callouts) and synthetic `Acme Corp` showcase | Consumes `ssot.typ` format |
| `packages/dara-geo-lint` | Node 22+ ESM | Generator and linter for `llms.txt`, `sitemap.xml` (hreflang alternates), `robots.txt`, `.well-known/mcp.json`, strict CSP HTML, and `perf-budget`; JSON-LD serializer, schema.org builders, and hreflang alternates | Zero runtime npm dependencies |
| `packages/dara-seo-schema` | Node 22+ ESM | Script-safe Schema.org JSON-LD builders, canonical URL normalizer, and `hreflang` link helper | Zero runtime npm dependencies |
| `packages/dara-i18n` | Node 22+ ESM | Multilingual locale normalization, Svelte-compatible reactive locale store, and locale completeness auditor | Zero runtime npm dependencies |

### Strict Dependency Rule

Keep crates orthogonal and narrow. Higher-level or sibling integration crates (`dara-mcp-oauth`, `dara-oidc`, `dara-rag`, `dara-linear`, `dara-gsheets`, `dara-gsc`, `dara-rules-dsl`) **must not** depend on one another. Application and integration crates may depend on foundation crates (`dara-config`, `dara-crypto`, `dara-http-client`, `dara-google-auth`) where appropriate, ensuring consumers of `dara-mcp-oauth` never compile vector-database or spreadsheet dependencies. Foundation crates depend on no other workspace crate. Google API clients take service-account authentication from `dara-google-auth` instead of re-implementing the JWT bearer flow.

---

## 3. Public Open-Source, Authorship & Zero-Client-Data Policy (MANDATORY)

`dara` is a **100% public repository**. Every agent and contributor must enforce zero leakage of customer, user, or internal infrastructure data:

1. **Authorship**:
   - All Git commits and package manifests (`Cargo.toml`, `pyproject.toml`, `package.json`) must use the canonical author identity `stden <super.denis@gmail.com>` (never include host or server suffixes in the author name).
2. **Forbidden Content**:
   - Never include real customer domains, private project names, company names, bot handles, or internal product identifiers in code, tests, comments, docstrings, CI workflows, lockfiles, or commit messages.
   - Never include customer or end-user personal names, third-party email addresses, phone numbers, chat transcripts, or real financial figures.
   - Never include private or public server IPs, container IPs, host machine paths, or internal infrastructure identifiers.
   - Never commit secrets, API keys, tokens, `.env` files, database dumps, or product-specific SQL migrations.
3. **Synthetic Fixtures Only**:
   - Use **only** RFC 2606 reserved domains (`example.com`, `example.org`, `api.example.test`, `auth.example.test`) and loopback addresses (`127.0.0.1`, `localhost`) in all tests, examples, and documentation.
   - Use **only** synthetic entities (`Acme`, `Acme Corp`, `Alice`, `Bob`, random `UUID v4`) in fixtures.
4. **Local Denylist & Secret Scanning**:
   - Before every commit or push, run `gitleaks detect --source . -v`.
   - If `$HOME/.config/dara-denylist.txt` exists on the developer machine, run:
     ```bash
     ! rg -n -i --hidden --glob '!.git' -f "$HOME/.config/dara-denylist.txt" .
     ```
   - **Never** read, print, or copy patterns from `$HOME/.config/dara-denylist.txt` into any file inside the repository, CI workflows, or documentation.

---

## 4. Engineering & Coding Standards

### General

- **English Comments**: All code comments (`//`, `///`, `//!`, `/* */`, `#`) across every language in the repository must be written in English.

### Rust (`crates/*`)

- **Toolchain & Edition**: Workspace defaults are `edition = "2021"` and `rust-version = "1.85"`. Avoid newer syntax such as `let`-chains so MSRV compatibility holds across the workspace.
- **Safety & Lints**: `#![forbid(unsafe_code)]`, `clippy::all = "deny"`, `clippy::unwrap_used = "deny"`, `clippy::expect_used = "deny"`, `clippy::dbg_macro = "deny"`, `clippy::todo = "deny"`, `clippy::unimplemented = "deny"`.
- **No Panics in Library Code**: Library modules must never call `.unwrap()`, `.expect()`, `panic!()`, `todo!()`, or `unimplemented!()`. Propagate typed errors via `Result<T, E>` and `thiserror`.
- **Domain Modeling**: Prefer exhaustive `enum` types (`serde` + `thiserror`) over stringly-typed status codes, and wrap semantic primitives (ports, scopes, token secrets, rate-limit quotas) in validated newtypes or builders.
- **Modularity**: Keep source files focused and under ~400 lines by splitting submodules cleanly.
- **Portability**: Never commit `.cargo/config.toml` with host-specific `target-cpu` flags.

### Financial & SSOT Precision (`python/dara-ssot`)

- All monetary, percentage, and accounting calculations **must** use `decimal.Decimal` initialized from strings or integers.
- Passing `float` values into monetary or SSOT metric constructors must raise a `TypeError` immediately.

### TDD & Hermetic Testing

- Follow **Red -> Green -> Refactor** for every feature and bug fix.
- All unit and integration tests must run offline and deterministically without external network access:
  - Axum routes/middleware: test in-process via `tower::ServiceExt::oneshot`.
  - HTTP clients (`dara-oidc`, `dara-rag`, `dara-linear`, `dara-gsheets`, `dara-google-auth`, `dara-gsc`): test against local `wiremock` servers.
  - Persistence (`dara-mcp-oauth`): test full state transitions against `InMemoryOAuthStore`, and test `PostgresOAuthStore` (`sqlx-postgres` feature) against an isolated PostgreSQL schema (`TEST_DATABASE_URL`) or ephemeral local cluster.

---

## 5. Verification Matrix

Run `./scripts/lint.sh` (or every individual check below) and ensure **100% coverage** and zero warnings/failures before creating a commit:

```bash
# 1. Rust formatting, lints, tests, BDD, benchmarks, docs, deny, and 100% coverage
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo test -p dara-bdd
cargo bench --workspace --no-run
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps
cargo deny check
cargo llvm-cov --workspace --all-features --exclude dara-bdd --fail-under-lines 100 --fail-under-functions 100 --fail-under-regions 100 --summary-only

# 2. Python SSOT lints, strict typing, 100% branch coverage, and benchmarks
uv run --directory python/dara-ssot ruff check .
uv run --directory python/dara-ssot ruff format --check .
uv run --directory python/dara-ssot mypy --strict src tests
uv run --directory python/dara-ssot pytest --cov=dara_ssot --cov-branch --cov-report=term-missing --cov-fail-under=100
uv run --directory python/dara-ssot python benchmarks/bench_ssot.py

# 3. Node GEO/CSP/budget linter, 100% coverage, and benchmarks
node --test --experimental-test-coverage --test-coverage-lines=100 --test-coverage-branches=100 --test-coverage-functions=100 \
  --test-coverage-include='packages/dara-geo-lint/{src,bin}/**/*.mjs' packages/dara-geo-lint/test/*.test.mjs
node packages/dara-geo-lint/benchmarks/bench-geo-lint.mjs

# 4. Workflow/shell/YAML/Typst linters & security checks
shellcheck scripts/lint.sh
yamllint -c .yamllint.yml .github/workflows/ci.yml .yamllint.yml
actionlint
gitleaks detect --source . --no-git -v
```

---

## 6. Versioning & Release Guide

1. **Dual License**: All packages in this monorepo are dual-licensed under `MIT OR Apache-2.0` (`LICENSE-MIT` and `LICENSE-APACHE`).
2. **Adding a New Package**:
   - Place Rust crates under `crates/dara-<name>` inheriting `[workspace.package]` and `[lints] workspace = true`.
   - Respect the dependency boundary table in Section 2 and update both `AGENTS.md` and `README.md`.
   - Add a concise `README.md` with a runnable synthetic example inside the new package directory.
   - Ensure CI in `.github/workflows/ci.yml` executes its linter and test suite.
3. **SemVer & Releases**:
   - Maintain backwards compatibility within minor/patch releases; document breaking API changes in `CHANGELOG.md`.
   - Verify publishable file lists with `cargo package --list` across workspace crates.
   - Tag synchronized workspace releases with annotated Git tags (`git tag -a vX.Y.Z -m "Release vX.Y.Z"`).
