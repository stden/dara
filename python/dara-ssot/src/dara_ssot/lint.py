"""Artifact drift checker and prose scanner forbidding hardcoded currency amounts outside SSOT."""

from __future__ import annotations

import re
from dataclasses import dataclass
from pathlib import Path

CURRENCY_LITERAL_RE = re.compile(
    r"(?:[$€£]\s*\d[\d,.\u00a0\u202f]*|\b\d[\d,.\u00a0\u202f]*\s*(?:USD|EUR|GBP)\b)"
)
CODE_FENCE_RE = re.compile(r"^\s*(?:```|~~~)")


@dataclass(frozen=True)
class CurrencyLeak:
    path: Path
    line: int
    match: str
    snippet: str


def scan_hardcoded_currency(
    paths: list[Path],
    *,
    ignore_filenames: set[str] | None = None,
) -> list[CurrencyLeak]:
    """Scan ``.typ`` and ``.md`` files for manual currency amounts outside ``ssot.typ``."""
    ignored = ignore_filenames if ignore_filenames is not None else {"ssot.typ"}
    leaks: list[CurrencyLeak] = []

    for target in paths:
        files = (
            sorted(p for p in target.rglob("*") if p.suffix in {".typ", ".md"})
            if target.is_dir()
            else [target]
        )
        for file_path in files:
            if file_path.name in ignored:
                continue
            in_fence = False
            for line_no, raw_line in enumerate(
                file_path.read_text(encoding="utf-8").splitlines(), start=1
            ):
                if file_path.suffix == ".md" and CODE_FENCE_RE.match(raw_line):
                    in_fence = not in_fence
                    continue
                if in_fence:
                    continue
                stripped = raw_line.strip()
                if stripped.startswith("//") or "ssot-allow-currency" in raw_line:
                    continue
                for found in CURRENCY_LITERAL_RE.finditer(raw_line):
                    leaks.append(
                        CurrencyLeak(
                            path=file_path,
                            line=line_no,
                            match=found.group(0),
                            snippet=stripped,
                        )
                    )
    return leaks


def check_artifacts(expected_files: dict[Path, str]) -> list[str]:
    """Verify every generated SSOT artifact exists and matches ``expected_files`` exactly."""
    errors: list[str] = []
    for path, expected_content in sorted(expected_files.items()):
        if not path.exists():
            errors.append(f"missing generated artifact: {path}")
            continue
        actual = path.read_text(encoding="utf-8")
        if actual != expected_content:
            errors.append(f"out-of-date generated artifact: {path} (re-run without --check)")
    return errors
