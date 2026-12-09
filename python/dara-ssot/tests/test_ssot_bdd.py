"""BDD scenarios for dara-ssot using pytest-bdd."""

from __future__ import annotations

import json
from dataclasses import dataclass, field
from decimal import Decimal
from pathlib import Path

from pytest_bdd import given, parsers, scenarios, then, when

from dara_ssot import (
    CheckStatus,
    SsotRegistry,
    emit_json,
    emit_typst,
    metric_key,
    render_bar_chart_svg,
    scan_hardcoded_currency,
)
from dara_ssot.cli import main

scenarios("features/ssot_lifecycle.feature")


@dataclass
class BddContext:
    registry: SsotRegistry | None = None
    json_out: str = ""
    typ_out: str = ""
    svg_out: str = ""
    tmp_dir: Path | None = None
    script_path: Path | None = None
    doc_path: Path | None = None
    status: CheckStatus = CheckStatus.OK
    extras: dict[str, object] = field(default_factory=dict)


@given(parsers.parse('a Decimal SSOT registry in namespace "{ns}"'), target_fixture="ctx")
def given_registry(ns: str) -> BddContext:
    return BddContext(registry=SsotRegistry(ns))


@when("I register Acme billing facts, money metrics, scalar metrics, and series")
def when_register_entries(ctx: BddContext) -> None:
    assert ctx.registry is not None
    ctx.registry.add_fact(metric_key("company"), "Acme Corp")
    ctx.registry.add_money("subtotal", "500.00", currency="USD", label="Subtotal")
    ctx.registry.add_money("total", Decimal("500.00"), currency="USD", label="Total")
    ctx.registry.add_metric("uptime", "99.9", unit="%", label="SLA")
    ctx.registry.add_series("quarters", [("Q1", Decimal("120")), ("Q2", Decimal("240"))])
    ctx.registry.add_invariant("match_total", lambda r: r.value("subtotal") == r.value("total"))


@then("invariants pass and generated JSON, Typst, and SVG artifacts are consistent")
def then_artifacts_consistent(ctx: BddContext) -> None:
    assert ctx.registry is not None
    assert ctx.registry.verify_invariants() == 1
    ctx.json_out = emit_json(ctx.registry)
    ctx.typ_out = emit_typst(ctx.registry)
    ctx.svg_out = render_bar_chart_svg("Quarterly Revenue", ctx.registry.series["quarters"])
    parsed = json.loads(ctx.json_out)
    assert parsed["namespace"] == "acme_bdd"
    assert "#let money(key) = ssot.money.at(key).formatted" in ctx.typ_out
    assert "<svg " in ctx.svg_out


@given(
    "emitted SSOT artifacts and a clean Typst document in a temporary directory",
    target_fixture="ctx",
)
def given_emitted_dir(tmp_path: Path) -> BddContext:
    example = Path(__file__).resolve().parents[1] / "examples" / "acme_registry.py"
    out_dir = tmp_path / "out"
    doc = tmp_path / "brief.typ"
    doc.write_text('Annual revenue is #money("revenue_annual").\n', encoding="utf-8")
    assert main(["--registry", str(example), "--out-dir", str(out_dir)]) == 0
    return BddContext(tmp_dir=out_dir, script_path=example, doc_path=doc)


@when("a hardcoded dollar figure is introduced into prose")
def when_introduce_leak(ctx: BddContext) -> None:
    assert ctx.doc_path is not None
    ctx.doc_path.write_text("Manual quote: $9,999 total.\n", encoding="utf-8")


@then("the currency scanner reports a leak and CLI check exits with status 1")
def then_leak_fails_check(ctx: BddContext) -> None:
    assert ctx.tmp_dir is not None
    assert ctx.script_path is not None
    assert ctx.doc_path is not None
    leaks = scan_hardcoded_currency([ctx.doc_path])
    assert len(leaks) == 1
    code = main(
        [
            "--registry",
            str(ctx.script_path),
            "--out-dir",
            str(ctx.tmp_dir),
            "--scan",
            str(ctx.doc_path),
            "--check",
        ]
    )
    ctx.status = CheckStatus.OK if code == 0 else CheckStatus.FAILED
    assert ctx.status == CheckStatus.FAILED
