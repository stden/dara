"""End-to-end subprocess CLI and Typst PDF compilation tests for dara-ssot."""

from __future__ import annotations

import json
import shutil
import subprocess
import sys
from pathlib import Path

import pytest


def _repo_root() -> Path:
    return Path(__file__).resolve().parents[3]


def _run_cli(*args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, "-m", "dara_ssot.cli", *args],
        cwd=_repo_root() / "python" / "dara-ssot",
        capture_output=True,
        text=True,
        check=False,
    )


def test_e2e_cli_emit_check_drift_and_currency_leak(tmp_path: Path) -> None:
    example = _repo_root() / "python" / "dara-ssot" / "examples" / "acme_registry.py"
    out_dir = tmp_path / "generated"
    docs_dir = tmp_path / "docs"
    docs_dir.mkdir(parents=True, exist_ok=True)
    clean_doc = docs_dir / "clean.typ"
    clean_doc.write_text('Annual revenue is #money("revenue_annual").\n', encoding="utf-8")

    # 1. Emit artifacts via real Python module CLI subprocess
    emit_res = _run_cli("--registry", str(example), "--out-dir", str(out_dir))
    assert emit_res.returncode == 0, emit_res.stderr
    assert (out_dir / "ssot.json").is_file()
    assert (out_dir / "ssot.typ").is_file()
    svg_files = list(out_dir.glob("*.svg"))
    assert svg_files, "expected at least one SVG chart emitted by CLI"

    payload = json.loads((out_dir / "ssot.json").read_text(encoding="utf-8"))
    assert payload["namespace"]

    # 2. Strict --check passes with clean Typst doc
    ok_check = _run_cli(
        "--registry",
        str(example),
        "--out-dir",
        str(out_dir),
        "--scan",
        str(docs_dir),
        "--check",
    )
    assert ok_check.returncode == 0, ok_check.stderr

    # 3. Drift in ssot.json triggers non-zero exit code
    (out_dir / "ssot.json").write_text('{"drifted": true}\n', encoding="utf-8")
    drift_res = _run_cli(
        "--registry",
        str(example),
        "--out-dir",
        str(out_dir),
        "--scan",
        str(docs_dir),
        "--check",
    )
    assert drift_res.returncode != 0

    # 4. Re-emit cleanly, then inject hardcoded currency leak ($12,500) -> non-zero exit
    assert _run_cli("--registry", str(example), "--out-dir", str(out_dir)).returncode == 0
    (docs_dir / "leak.typ").write_text("Contract fee is $12,500 per year.\n", encoding="utf-8")
    leak_res = _run_cli(
        "--registry",
        str(example),
        "--out-dir",
        str(out_dir),
        "--scan",
        str(docs_dir),
        "--check",
    )
    assert leak_res.returncode != 0


def test_e2e_typst_compile_acme_report_pdf(tmp_path: Path) -> None:
    typst_bin = shutil.which("typst")
    if typst_bin is None:
        pytest.skip("typst CLI is not installed in PATH")

    typst_root = _repo_root() / "typst" / "dara-dsl"
    report_typ = typst_root / "examples" / "acme-report.typ"
    pdf_out = tmp_path / "acme-report.pdf"

    res = subprocess.run(
        [typst_bin, "compile", "--root", str(typst_root), str(report_typ), str(pdf_out)],
        capture_output=True,
        text=True,
        check=False,
    )
    assert res.returncode == 0, res.stderr
    pdf_bytes = pdf_out.read_bytes()
    assert pdf_bytes.startswith(b"%PDF-")
    assert len(pdf_bytes) > 1000
