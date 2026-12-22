"""Comprehensive unit, branch, and CLI tests for dara-ssot (100% branch coverage)."""

from __future__ import annotations

import json
import runpy
import sys
from decimal import Decimal
from pathlib import Path

import pytest

from dara_ssot import (
    ChartBar,
    CheckStatus,
    InvariantError,
    MetricKind,
    MoneyMetric,
    SsotRegistry,
    check_artifacts,
    emit_json,
    emit_typst,
    format_money,
    metric_key,
    render_bar_chart_svg,
    scan_hardcoded_currency,
    table_id,
    to_decimal,
)
from dara_ssot.cli import load_registry_from_script, main


def test_enums_newtypes_and_decimal_validation() -> None:
    assert MetricKind.MONEY.value == "money"
    assert CheckStatus.OK.value == "ok"
    assert metric_key("arr_usd") == "arr_usd"
    assert table_id("pricing_v1") == "pricing_v1"

    with pytest.raises(ValueError, match="invalid SSOT identifier"):
        metric_key("1Bad")

    assert to_decimal(Decimal("12.50")) == Decimal("12.50")
    assert to_decimal(42) == Decimal("42")
    assert to_decimal(" 7.25 ") == Decimal("7.25")

    for bad in (19.99, True):
        with pytest.raises(TypeError, match="float and bool"):
            to_decimal(bad)  # type: ignore[arg-type]

    with pytest.raises(TypeError, match="unsupported numeric type"):
        to_decimal(object())  # type: ignore[arg-type]

    for bad_str in ("", "   ", "not-a-number"):
        with pytest.raises(ValueError):
            to_decimal(bad_str)

    with pytest.raises(ValueError, match="non-finite"):
        to_decimal(Decimal("NaN"))

    reg = SsotRegistry("acme_test")
    with pytest.raises(TypeError, match="float"):
        reg.add_money("bad_price", 49.95, currency="USD", label="Bad")  # type: ignore[arg-type]
    with pytest.raises(TypeError, match="float"):
        reg.add_metric("bad_ratio", 0.5, label="Bad")  # type: ignore[arg-type]


def test_registry_constraints_and_empty_vs_populated_emitters() -> None:
    empty_reg = SsotRegistry("empty_ns")
    empty_typ = emit_typst(empty_reg)
    assert "_empty: none," in empty_typ
    assert json.loads(emit_json(empty_reg))["namespace"] == "empty_ns"

    reg = SsotRegistry("acme_billing")
    reg.add_fact("org", "Acme Corp")
    with pytest.raises(ValueError, match="duplicate"):
        reg.add_fact("org", "Duplicate")
    with pytest.raises(ValueError, match="non-empty"):
        reg.add_fact("blank", "   ")
    with pytest.raises(ValueError, match="currency"):
        reg.add_money("fee", "10.00", currency="us", label="Bad Currency")
    with pytest.raises(ValueError, match="empty"):
        reg.add_series("empty_series", [])

    reg.add_money("subtotal", "1000.00", currency="USD", label="Subtotal")
    reg.add_money("refund", "-12.34", currency="CHF", label="Refund", unit_suffix=" net")
    reg.add_money("total", Decimal("987.66"), currency="EUR", label="Total")
    reg.add_metric("margin_pct", "82.4", unit="%", label="Gross Margin")
    reg.add_invariant(
        "total_matches", lambda r: r.value("subtotal") + r.value("refund") == r.value("total")
    )

    assert reg.value("subtotal") == Decimal("1000.00")
    assert reg.value("margin_pct") == Decimal("82.4")
    with pytest.raises(KeyError):
        reg.value("missing")

    assert format_money(MoneyMetric("r", Decimal("-12.34"), "CHF", "Refund", " net")) == (
        "-CHF 12.34 net"
    )
    assert reg.verify_invariants() == 1

    parsed = json.loads(emit_json(reg))
    assert parsed["money"]["subtotal"]["minor_units"] == 100000
    assert parsed["money"]["subtotal"]["formatted"] == "$1,000"

    typ = emit_typst(reg)
    assert "#let money(key) = ssot.money.at(key).formatted" in typ
    assert 'formatted: "$1,000"' in typ

    reg.add_invariant("broken", lambda r: r.value("total") == Decimal("0"))
    with pytest.raises(InvariantError):
        reg.verify_invariants()


def test_charts_handles_bar_variants_zeros_and_errors() -> None:
    with pytest.raises(ValueError, match="empty"):
        render_bar_chart_svg("Empty", [])

    with pytest.raises(ValueError, match="non-negative"):
        render_bar_chart_svg("Neg", [("Q1", Decimal("-1"))])

    zero_svg = render_bar_chart_svg(
        "Zero Baseline",
        [ChartBar("Q1", Decimal("0"), display="$0"), ("Q2", 0)],
    )
    assert "$0" in zero_svg

    svg = render_bar_chart_svg(
        "Quarterly Bookings <Acme>",
        [("Q1", Decimal("120")), ("Q2", Decimal("180"))],
        value_prefix="$",
        value_suffix="k",
    )
    assert svg.startswith("<svg ")
    assert "&lt;Acme&gt;" in svg
    assert "$180k" in svg


def test_lint_scanner_and_cli_script_loader_branches(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    # Unloadable module path (no spec)
    with pytest.raises(RuntimeError, match="cannot load registry"):
        load_registry_from_script(tmp_path / "not_a_py_file.txt")

    no_builder = tmp_path / "no_builder.py"
    no_builder.write_text("VALUE = 1\n", encoding="utf-8")
    with pytest.raises(RuntimeError, match="build_registry"):
        load_registry_from_script(no_builder)

    bad_return = tmp_path / "bad_return.py"
    bad_return.write_text("def build_registry():\n    return 'not-a-registry'\n", encoding="utf-8")
    with pytest.raises(TypeError, match="SsotRegistry"):
        load_registry_from_script(bad_return)

    # Directory scanning with ignored ssot.typ, comments, fences, allow marker, and .txt skip
    scan_dir = tmp_path / "docs"
    scan_dir.mkdir()
    (scan_dir / "ssot.typ").write_text('"$999" in generated ssot\n', encoding="utf-8")
    (scan_dir / "notes.txt").write_text("$123 in plain text ignored\n", encoding="utf-8")
    (scan_dir / "clean.md").write_text(
        "# Docs\n\n```typst\n$500 inside code fence\n```\nOutside text.\n",
        encoding="utf-8",
    )
    (scan_dir / "allowed.typ").write_text(
        "// comment $400 ignored\n#text[$100] // ssot-allow-currency\n",
        encoding="utf-8",
    )
    assert scan_hardcoded_currency([scan_dir]) == []
    assert len(scan_hardcoded_currency([scan_dir], ignore_filenames=set())) == 1

    # Check missing artifact detection
    missing_errs = check_artifacts({tmp_path / "missing.json": "{}\n"})
    assert len(missing_errs) == 1

    # Full CLI emit & check cycle + __main__ entrypoints
    example_script = Path(__file__).resolve().parents[1] / "examples" / "acme_registry.py"
    out_dir = tmp_path / "generated"
    clean_doc = tmp_path / "report.typ"
    clean_doc.write_text(
        '#import "generated/ssot.typ": money\nTotal is #money("revenue_annual").\n',
        encoding="utf-8",
    )

    assert main(["--registry", str(example_script), "--out-dir", str(out_dir)]) == 0
    assert (out_dir / "ssot.json").exists()
    assert (out_dir / "ssot.typ").exists()
    assert (out_dir / "quarterly-revenue-k.svg").exists()

    assert (
        main(
            [
                "--registry",
                str(example_script),
                "--out-dir",
                str(out_dir),
                "--scan",
                str(clean_doc),
                "--check",
            ]
        )
        == 0
    )

    leaky_doc = tmp_path / "leaky.typ"
    leaky_doc.write_text("Manual override price is $1,450 per seat.\n", encoding="utf-8")
    assert len(scan_hardcoded_currency([leaky_doc])) == 1
    assert (
        main(
            [
                "--registry",
                str(example_script),
                "--out-dir",
                str(out_dir),
                "--scan",
                str(leaky_doc),
                "--check",
            ]
        )
        == 1
    )

    (out_dir / "ssot.json").write_text("{}\n", encoding="utf-8")
    assert main(["--registry", str(example_script), "--out-dir", str(out_dir), "--check"]) == 1

    # Exercise __main__.py and cli.py `if __name__ == "__main__":` guards cleanly (both branches)
    runpy.run_module("dara_ssot.__main__", run_name="dara_ssot.import_check")
    monkeypatch.setattr(
        sys,
        "argv",
        ["dara-ssot", "--registry", str(example_script), "--out-dir", str(out_dir)],
    )
    with pytest.raises(SystemExit) as pkg_exit:
        runpy.run_module("dara_ssot", run_name="__main__")
    assert pkg_exit.value.code == 0

    with pytest.raises(SystemExit) as cli_exit:
        runpy.run_module("dara_ssot.cli", run_name="__main__")
    assert cli_exit.value.code == 0


def test_large_registry_deterministic_emission_and_multi_currency_scan(tmp_path: Path) -> None:
    reg = SsotRegistry("scale_check")
    for idx in range(25):
        reg.add_fact(f"label_{idx}", f"Üksus {idx}")
        reg.add_money(
            f"amount_{idx}", Decimal(f"{100 + idx}.25"), currency="EUR", label=f"Amount {idx}"
        )
        reg.add_metric(f"ratio_{idx}", Decimal(f"{idx}.5"), unit="%", label=f"Ratio {idx}")

    first_json = emit_json(reg)
    second_json = emit_json(reg)
    assert first_json == second_json
    parsed = json.loads(first_json)
    assert len(parsed["money"]) == 25
    assert parsed["facts"]["label_0"] == "Üksus 0"
    assert emit_typst(reg) == emit_typst(reg)

    doc = tmp_path / "mixed.typ"
    doc.write_text("Price is €499 and USD 250.\n", encoding="utf-8")
    findings = scan_hardcoded_currency([doc])
    assert len(findings) >= 1
