"""Decimal-strict Single Source of Truth registry, emitters, SVG charts, and drift scanner."""

from .charts import ChartBar, render_bar_chart_svg
from .emit import emit_json, emit_typst, format_money
from .lint import CurrencyLeak, check_artifacts, scan_hardcoded_currency
from .registry import (
    CheckStatus,
    InvariantError,
    MetricKey,
    MetricKind,
    MoneyMetric,
    ScalarMetric,
    SsotRegistry,
    TableId,
    metric_key,
    table_id,
    to_decimal,
)

__all__ = [
    "ChartBar",
    "CheckStatus",
    "CurrencyLeak",
    "InvariantError",
    "MetricKey",
    "MetricKind",
    "MoneyMetric",
    "ScalarMetric",
    "SsotRegistry",
    "TableId",
    "check_artifacts",
    "emit_json",
    "emit_typst",
    "format_money",
    "metric_key",
    "render_bar_chart_svg",
    "scan_hardcoded_currency",
    "table_id",
    "to_decimal",
]
