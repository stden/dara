#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

BASE_TARGET_DIR="$(cargo metadata --no-deps --format-version 1 | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')"
case "$BASE_TARGET_DIR" in
  ""|"$ROOT_DIR"/*|*/dara) ;;
  *) export CARGO_TARGET_DIR="$BASE_TARGET_DIR/dara" ;;
esac

echo "==> 1. Rust multi-crate live-HTTP & cross-language E2E tests (dara-bdd --test e2e)"
cargo test -p dara-bdd --test e2e -- --nocapture

echo "==> 2. typ2docx CLI end-to-end compilation tests"
cargo test -p dara-typ2docx --test cli_compile -- --nocapture

echo "==> 3. Python dara-ssot CLI & Typst PDF compilation E2E tests"
uv run --directory python/dara-ssot pytest tests/test_e2e.py -v

echo "==> 4. Node dara-geo-lint CLI & HTTP server E2E tests"
node --test packages/dara-geo-lint/test/e2e.test.mjs

echo "==> ALL E2E TESTS PASSED"
