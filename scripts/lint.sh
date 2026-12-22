#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

BASE_TARGET_DIR="$(cargo metadata --no-deps --format-version 1 | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')"
case "$BASE_TARGET_DIR" in
  ""|"$ROOT_DIR"/*|*/dara) ;;
  *) export CARGO_TARGET_DIR="$BASE_TARGET_DIR/dara" ;;
esac

echo "==> 1. Rust format, clippy, tests, BDD, benches, doc, deny, machete, 100% coverage"
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo llvm-cov --workspace --all-features --exclude dara-bdd \
  --fail-under-lines 100 --fail-under-functions 100 \
  --fail-under-regions 100 --summary-only
cargo test -p dara-mcp-oauth --all-features --test oauth_tests
cargo test -p dara-bdd
cargo test --workspace --all-features --doc
cargo bench --workspace --benches -- --test
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps

if command -v cargo-deny >/dev/null 2>&1; then
  cargo deny check
fi
if command -v cargo-machete >/dev/null 2>&1; then
  cargo machete \
    crates/dara-config \
    crates/dara-crypto \
    crates/dara-http-client \
    crates/dara-google-auth \
    crates/dara-service \
    crates/dara-mcp-oauth \
    crates/dara-mcp-server \
    crates/dara-rate-limit \
    crates/dara-notify \
    crates/dara-oidc \
    crates/dara-rag \
    crates/dara-linear \
    crates/dara-gsheets \
    crates/dara-gsc \
    crates/dara-rules-dsl \
    crates/dara-auth-jwt \
    crates/dara-sanitize \
    crates/dara-llm \
    crates/dara-seo-audit \
    crates/dara-seo \
    crates/dara-bdd
fi

echo "==> 2. Python SSOT (ruff, mypy --strict, pytest 100% branch cov, drift check, bench)"
uv run --directory python/dara-ssot ruff check .
uv run --directory python/dara-ssot ruff format --check .
uv run --directory python/dara-ssot mypy --strict src tests
uv run --directory python/dara-ssot pytest --cov=dara_ssot --cov-branch --cov-report=term-missing --cov-fail-under=100 -v
uv run --directory python/dara-ssot python benchmarks/bench_ssot.py
uv run --directory python/dara-ssot dara-ssot \
  --registry examples/acme_registry.py \
  --out-dir ../../typst/dara-dsl/examples/generated \
  --scan ../../typst/dara-dsl \
  --check

echo "==> 3. Node packages (eslint, 100% coverage, bench)"
if command -v eslint >/dev/null 2>&1; then
  eslint --config packages/dara-geo-lint/eslint.config.mjs \
    packages/dara-geo-lint/src \
    packages/dara-geo-lint/bin \
    packages/dara-geo-lint/test \
    packages/dara-geo-lint/benchmarks \
    packages/dara-i18n/src \
    packages/dara-i18n/test \
    packages/dara-i18n/benchmarks \
    packages/dara-seo-schema/src \
    packages/dara-seo-schema/test \
    packages/dara-seo-schema/benchmarks
fi
node --test \
  --experimental-test-coverage \
  --test-coverage-lines=100 \
  --test-coverage-branches=100 \
  --test-coverage-functions=100 \
  --test-coverage-include='packages/dara-geo-lint/{src,bin}/**/*.mjs' \
  packages/dara-geo-lint/test/*.test.mjs
node packages/dara-geo-lint/benchmarks/bench-geo-lint.mjs
node --test \
  --experimental-test-coverage \
  --test-coverage-lines=100 \
  --test-coverage-branches=100 \
  --test-coverage-functions=100 \
  --test-coverage-include='packages/dara-seo-schema/src/**/*.mjs' \
  packages/dara-seo-schema/test/*.test.mjs
node packages/dara-seo-schema/benchmarks/bench-seo-schema.mjs
node --test \
  --experimental-test-coverage \
  --test-coverage-lines=100 \
  --test-coverage-branches=100 \
  --test-coverage-functions=100 \
  --test-coverage-include='packages/dara-i18n/src/**/*.mjs' \
  packages/dara-i18n/test/*.test.mjs
node packages/dara-i18n/benchmarks/bench-i18n.mjs

echo "==> 4. Workflow, shell, YAML, and Typst linters"
if command -v shellcheck >/dev/null 2>&1; then
  shellcheck -S warning scripts/lint.sh scripts/e2e.sh
fi
if command -v yamllint >/dev/null 2>&1; then
  yamllint -c .yamllint.yml .github/workflows/*.yml .yamllint.yml .pre-commit-config.yaml
fi
if command -v actionlint >/dev/null 2>&1; then
  actionlint
fi
if command -v typst >/dev/null 2>&1; then
  tmp_pdf="$(mktemp --suffix=.pdf)"
  trap 'rm -f "$tmp_pdf"' EXIT
  typst compile --root typst/dara-dsl typst/dara-dsl/examples/acme-report.typ "$tmp_pdf"
fi

echo "==> 5. Secret and local privacy denylist audit"
if command -v gitleaks >/dev/null 2>&1; then
  gitleaks detect --source . -v
fi
if [ -f "$HOME/.config/dara-denylist.txt" ]; then
  if rg -n -i --hidden --glob '!.git' \
    -f "$HOME/.config/dara-denylist.txt" .; then
    echo "ERROR: local denylist match detected" >&2
    exit 1
  fi
fi

echo "==> ALL CHECKS PASSED"
