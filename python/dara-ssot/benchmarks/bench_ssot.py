"""Microbenchmarks for dara-ssot emitters, SVG renderer, and currency scanner."""

from __future__ import annotations

import tempfile
import timeit
from decimal import Decimal
from pathlib import Path

from dara_ssot import (
    SsotRegistry,
    emit_json,
    emit_typst,
    render_bar_chart_svg,
    scan_hardcoded_currency,
)


def main() -> None:
    reg = SsotRegistry("acme_bench")
    reg.add_fact("org", "Acme Corp")
    reg.add_money("arr", Decimal("1250000.00"), currency="USD", label="ARR")
    reg.add_metric("nrr", Decimal("118.4"), unit="%", label="NRR")
    bars = [(f"Q{idx}", Decimal(100 * idx)) for idx in range(1, 5)]

    large_reg = SsotRegistry("acme_large")
    for idx in range(100):
        large_reg.add_fact(f"fact_{idx}", f"Value {idx}")
        large_reg.add_money(
            f"rev_{idx}", Decimal(f"{1000 + idx}.50"), currency="EUR", label=f"Rev {idx}"
        )
        large_reg.add_metric(f"kpi_{idx}", Decimal(f"{idx}.25"), unit="%", label=f"KPI {idx}")
    many_bars = [(f"M{idx:02d}", Decimal(50 * idx)) for idx in range(1, 13)]

    with tempfile.TemporaryDirectory() as tmp:
        doc = Path(tmp) / "sample.typ"
        doc.write_text('ARR is #money("arr").\n', encoding="utf-8")
        many_docs: list[Path] = []
        for idx in range(20):
            p = Path(tmp) / f"chapter_{idx:02d}.typ"
            p.write_text(
                f'= Chapter {idx}\nRevenue is #money("rev_{idx}") and #metric("kpi_{idx}").\n',
                encoding="utf-8",
            )
            many_docs.append(p)
        benchmarks: list[tuple[str, float, int]] = [
            ("emit_json", timeit.timeit(lambda: emit_json(reg), number=1000), 1000),
            ("emit_json_300_entries", timeit.timeit(lambda: emit_json(large_reg), number=100), 100),
            ("emit_typst", timeit.timeit(lambda: emit_typst(reg), number=1000), 1000),
            (
                "emit_typst_300_entries",
                timeit.timeit(lambda: emit_typst(large_reg), number=100),
                100,
            ),
            (
                "render_bar_chart_svg",
                timeit.timeit(lambda: render_bar_chart_svg("Revenue", bars), number=1000),
                1000,
            ),
            (
                "render_bar_chart_12_bars",
                timeit.timeit(lambda: render_bar_chart_svg("Annual", many_bars), number=500),
                500,
            ),
            (
                "scan_hardcoded_currency",
                timeit.timeit(lambda: scan_hardcoded_currency([doc]), number=500),
                500,
            ),
            (
                "scan_currency_20_files",
                timeit.timeit(lambda: scan_hardcoded_currency(many_docs), number=100),
                100,
            ),
        ]
        for name, elapsed_s, iters in benchmarks:
            us_per_op = (elapsed_s / iters) * 1_000_000.0
            print(f"{name:26s}: {iters:5d} iters in {elapsed_s:.4f}s ({us_per_op:.2f} us/op)")


if __name__ == "__main__":
    main()
