"""Unit and CLI integration tests for dara-ssot."""

from __future__ import annotations

import json
from decimal import Decimal
from pathlib import Path

import pytest

from dara_ssot import (
    InvariantError,
    SsotRegistry,
    emit_json,
    emit_typst,
    render_bar_chart_svg,
    scan_hardcoded_currency,
    to_decimal,
)
from dara_ssot.cli import main


def test_float_inputs_are_strictly_rejected() -> None:
    with pytest.raises(TypeError, match="float"):
        to_decimal(19.99)  # type: ignore[arg-type]

    reg = SsotRegistry("acme_test")
    with pytest.raises(TypeError, match="float"):
        reg.add_money("bad_price", 49.95, currency="USD", label="Bad")  # type: ignore[arg-type]
    with pytest.raises(TypeError, match="float"):
        reg.add_metric("bad_ratio", 0.5, label="Bad")  # type: ignore[arg-type]


def test_invariants_json_typst_and_svg_emission() -> None:
    reg = SsotRegistry("acme_billing")
    reg.add_fact("org", "Acme Corp")
    reg.add_money("subtotal", "1000.00", currency="USD", label="Subtotal")
    reg.add_money("tax", "200.00", currency="USD", label="Tax")
    reg.add_money("total", Decimal("1200.00"), currency="USD", label="Total")
    reg.add_metric("margin_pct", "82.4", unit="%", label="Gross Margin")
    reg.add_invariant(
        "total_matches", lambda r: r.value("subtotal") + r.value("tax") == r.value("total")
    )

    assert reg.verify_invariants() == 1

    parsed = json.loads(emit_json(reg))
    assert parsed["money"]["total"]["minor_units"] == 120000
    assert parsed["money"]["total"]["formatted"] == "$1,200"

    typ = emit_typst(reg)
    assert "#let money(key) = ssot.money.at(key).formatted" in typ
    assert 'formatted: "$1,200"' in typ

    svg = render_bar_chart_svg(
        "Quarterly Bookings <Acme>",
        [("Q1", Decimal("120")), ("Q2", Decimal("180"))],
        value_prefix="$",
        value_suffix="k",
    )
    assert svg.startswith("<svg ")
    assert "&lt;Acme&gt;" in svg
    assert "$180k" in svg

    reg.add_invariant("broken", lambda r: r.value("total") == Decimal("0"))
    with pytest.raises(InvariantError):
        reg.verify_invariants()


def test_cli_emit_check_drift_and_currency_leak_scanner(tmp_path: Path) -> None:
    example_script = Path(__file__).resolve().parents[1] / "examples" / "acme_registry.py"
    out_dir = tmp_path / "generated"
    clean_doc = tmp_path / "report.typ"
    clean_doc.write_text(
        '#import "generated/ssot.typ": money\nTotal is #money("revenue_annual").\n'
    )

    # Emit artifacts
    assert main(["--registry", str(example_script), "--out-dir", str(out_dir)]) == 0
    assert (out_dir / "ssot.json").exists()
    assert (out_dir / "ssot.typ").exists()
    assert (out_dir / "quarterly-revenue-k.svg").exists()

    # --check succeeds on clean doc & fresh artifacts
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

    # Hardcoded currency in .typ fails --check
    leaky_doc = tmp_path / "leaky.typ"
    leaky_doc.write_text("Manual override price is $1,450 per seat.\n")
    leaks = scan_hardcoded_currency([leaky_doc])
    assert len(leaks) == 1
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

    # Modifying generated ssot.json triggers drift error in --check
    (out_dir / "ssot.json").write_text("{}\n")
    assert main(["--registry", str(example_script), "--out-dir", str(out_dir), "--check"]) == 1
