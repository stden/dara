"""Synthetic Acme Corp SSOT registry used by examples and typst/dara-dsl."""

from __future__ import annotations

from decimal import Decimal

from dara_ssot import SsotRegistry


def build_registry() -> SsotRegistry:
    reg = SsotRegistry(namespace="acme_cloud_fy26")
    reg.add_fact("company_name", "Acme Corp")
    reg.add_fact("report_period", "FY 2026 Operating Summary")
    reg.add_fact("primary_domain", "https://acme.example.com")

    q1 = reg.add_money("revenue_q1", "120000.00", currency="USD", label="Q1 Subscription Revenue")
    q2 = reg.add_money("revenue_q2", "145000.00", currency="USD", label="Q2 Subscription Revenue")
    q3 = reg.add_money("revenue_q3", "175000.00", currency="USD", label="Q3 Subscription Revenue")
    q4 = reg.add_money("revenue_q4", "210000.00", currency="USD", label="Q4 Subscription Revenue")

    annual_total = q1.amount + q2.amount + q3.amount + q4.amount
    reg.add_money("revenue_annual", annual_total, currency="USD", label="FY26 Annual Revenue")
    reg.add_money("tier_pro_monthly", "49.00", currency="USD", label="Pro Plan", unit_suffix="/mo")

    reg.add_metric("net_retention_pct", Decimal("118.5"), unit="%", label="Net Dollar Retention")
    reg.add_metric("uptime_pct", Decimal("99.98"), unit="%", label="Platform Availability")
    reg.add_metric("active_customers", 420, unit="", label="Active Enterprise Accounts")

    reg.add_series(
        "quarterly_revenue_k",
        [
            ("Q1", Decimal("120")),
            ("Q2", Decimal("145")),
            ("Q3", Decimal("175")),
            ("Q4", Decimal("210")),
        ],
    )

    reg.add_invariant(
        "quarters_equal_annual",
        lambda r: (
            r.value("revenue_q1")
            + r.value("revenue_q2")
            + r.value("revenue_q3")
            + r.value("revenue_q4")
            == r.value("revenue_annual")
        ),
    )
    return reg
