"""Dependency-free deterministic SVG vector chart generator backed by Decimal coordinates."""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass
from decimal import ROUND_HALF_UP, Decimal
from html import escape

from .registry import to_decimal


@dataclass(frozen=True)
class ChartBar:
    label: str
    value: Decimal
    display: str | None = None


def _fmt_coord(val: Decimal) -> str:
    q = val.quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
    return f"{q:.2f}"


def render_bar_chart_svg(
    title: str,
    bars: Sequence[ChartBar | tuple[str, Decimal | int | str]],
    *,
    width: int = 560,
    height: int = 280,
    accent: str = "#1d4ed8",
    value_prefix: str = "",
    value_suffix: str = "",
) -> str:
    """Render a clean, accessible, standalone vector SVG bar chart using ``Decimal`` math."""
    if not bars:
        raise ValueError("bars list cannot be empty")

    normalized: list[ChartBar] = []
    for item in bars:
        if isinstance(item, ChartBar):
            dec = to_decimal(item.value)
            normalized.append(ChartBar(label=item.label, value=dec, display=item.display))
        else:
            lbl, raw_val = item
            dec = to_decimal(raw_val)
            normalized.append(ChartBar(label=lbl, value=dec))

    if any(b.value < 0 for b in normalized):
        raise ValueError("bar chart values must be non-negative")

    max_val = max((b.value for b in normalized), default=Decimal(1))
    if max_val == 0:
        max_val = Decimal(1)

    pad_left = Decimal(48)
    pad_right = Decimal(24)
    pad_top = Decimal(52)
    pad_bottom = Decimal(44)
    plot_w = Decimal(width) - pad_left - pad_right
    plot_h = Decimal(height) - pad_top - pad_bottom
    count = Decimal(len(normalized))
    slot_w = plot_w / count
    bar_w = (slot_w * Decimal("0.58")).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)

    lines = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" '
        f'width="{width}" height="{height}" role="img" aria-label="{escape(title)}">',
        f"  <title>{escape(title)}</title>",
        f'  <rect x="0" y="0" width="{width}" height="{height}" '
        'rx="8" fill="#ffffff" stroke="#e2e8f0"/>',
        f'  <text x="{_fmt_coord(pad_left)}" y="28" font-family="system-ui, sans-serif" '
        f'font-size="15" font-weight="600" fill="#0f172a">{escape(title)}</text>',
    ]

    for step in range(5):
        ratio = Decimal(step) / Decimal(4)
        y = pad_top + plot_h * (Decimal(1) - ratio)
        lines.append(
            f'  <line x1="{_fmt_coord(pad_left)}" y1="{_fmt_coord(y)}" '
            f'x2="{_fmt_coord(Decimal(width) - pad_right)}" y2="{_fmt_coord(y)}" '
            'stroke="#e2e8f0" stroke-dasharray="3 3"/>'
        )

    for idx, bar in enumerate(normalized):
        bar_h = (bar.value / max_val) * plot_h
        x = pad_left + Decimal(idx) * slot_w + (slot_w - bar_w) / Decimal(2)
        y = pad_top + plot_h - bar_h
        center_x = x + bar_w / Decimal(2)
        disp = (
            bar.display if bar.display is not None else f"{value_prefix}{bar.value}{value_suffix}"
        )
        lines.extend(
            [
                f'  <rect x="{_fmt_coord(x)}" y="{_fmt_coord(y)}" '
                f'width="{_fmt_coord(bar_w)}" height="{_fmt_coord(bar_h)}" '
                f'rx="4" fill="{escape(accent)}"/>',
                f'  <text x="{_fmt_coord(center_x)}" y="{_fmt_coord(y - Decimal(6))}" '
                'text-anchor="middle" font-family="system-ui, sans-serif" '
                f'font-size="11" font-weight="600" fill="#1e293b">{escape(disp)}</text>',
                f'  <text x="{_fmt_coord(center_x)}" '
                f'y="{_fmt_coord(pad_top + plot_h + Decimal(20))}" '
                'text-anchor="middle" font-family="system-ui, sans-serif" '
                f'font-size="12" fill="#475569">{escape(bar.label)}</text>',
            ]
        )

    lines.append("</svg>\n")
    return "\n".join(lines)
