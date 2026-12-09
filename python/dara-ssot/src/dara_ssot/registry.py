"""Decimal-only SSOT registry with strict float rejection and invariant verification."""

from __future__ import annotations

import re
from collections.abc import Callable
from dataclasses import dataclass
from decimal import ROUND_HALF_UP, Decimal, InvalidOperation
from enum import StrEnum
from typing import NewType

IDENT_RE = re.compile(r"^[a-z][a-z0-9_]{0,63}$")
CURRENCY_RE = re.compile(r"^[A-Z]{3}$")

MetricKey = NewType("MetricKey", str)
TableId = NewType("TableId", str)


class MetricKind(StrEnum):
    """Classification of entries registered in an [`SsotRegistry`]."""

    FACT = "fact"
    MONEY = "money"
    SCALAR = "scalar"
    SERIES = "series"


class CheckStatus(StrEnum):
    """Outcome status emitted by SSOT verification and CLI checks."""

    OK = "ok"
    FAILED = "failed"


def metric_key(raw: str) -> MetricKey:
    """Validate and construct a [`MetricKey`] identifier."""
    return MetricKey(_validate_id(raw))


def table_id(raw: str) -> TableId:
    """Validate and construct a [`TableId`] identifier."""
    return TableId(_validate_id(raw))


class InvariantError(ValueError):
    """Raised when a registered SSOT numeric or structural invariant fails."""


def to_decimal(raw: Decimal | int | str) -> Decimal:
    """Convert ``Decimal``, ``int``, or ``str`` to a finite ``Decimal``, rejecting ``float``."""
    if isinstance(raw, bool) or isinstance(raw, float):
        raise TypeError(
            "float and bool are prohibited in dara-ssot; "
            f"pass Decimal, int, or str (got {type(raw).__name__})"
        )
    if isinstance(raw, Decimal):
        val = raw
    elif isinstance(raw, int):
        val = Decimal(raw)
    elif isinstance(raw, str):
        stripped = raw.strip()
        if not stripped:
            raise ValueError("empty numeric string")
        try:
            val = Decimal(stripped)
        except InvalidOperation as exc:
            raise ValueError(f"invalid Decimal literal: {raw!r}") from exc
    else:
        raise TypeError(f"unsupported numeric type {type(raw).__name__}")

    if not val.is_finite():
        raise ValueError(f"non-finite Decimal value: {val!r}")
    return val


def _validate_id(key: str) -> str:
    if not IDENT_RE.match(key):
        raise ValueError(f"invalid SSOT identifier {key!r} (expected snake_case)")
    return key


@dataclass(frozen=True)
class MoneyMetric:
    """Exact monetary metric quantized to 2 decimal places (minor units)."""

    key: str
    amount: Decimal
    currency: str
    label: str
    unit_suffix: str = ""
    kind: MetricKind = MetricKind.MONEY

    @property
    def minor_units(self) -> int:
        quantized = self.amount.quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
        return int(quantized * 100)


@dataclass(frozen=True)
class ScalarMetric:
    """Exact non-monetary Decimal metric (percentages, ratios, counts)."""

    key: str
    value: Decimal
    unit: str
    label: str
    kind: MetricKind = MetricKind.SCALAR


class SsotRegistry:
    """Declarative Single Source of Truth registry for facts, metrics, and invariants."""

    def __init__(self, namespace: str) -> None:
        self.namespace = _validate_id(namespace)
        self.facts: dict[str, str] = {}
        self.money: dict[str, MoneyMetric] = {}
        self.metrics: dict[str, ScalarMetric] = {}
        self.series: dict[str, list[tuple[str, Decimal]]] = {}
        self._invariants: list[tuple[str, Callable[[SsotRegistry], bool]]] = []
        self._all_keys: set[str] = set()

    def _reserve_key(self, key: str) -> str:
        _validate_id(key)
        if key in self._all_keys:
            raise ValueError(f"duplicate SSOT key {key!r}")
        self._all_keys.add(key)
        return key

    def add_fact(self, key: str, text: str) -> None:
        self._reserve_key(key)
        if not isinstance(text, str) or not text.strip():
            raise ValueError(f"fact {key!r} must be a non-empty string")
        self.facts[key] = text.strip()

    def add_money(
        self,
        key: str,
        amount: Decimal | int | str,
        *,
        currency: str = "USD",
        label: str,
        unit_suffix: str = "",
    ) -> MoneyMetric:
        self._reserve_key(key)
        if not CURRENCY_RE.match(currency):
            raise ValueError(f"invalid ISO-4217 currency code {currency!r}")
        dec = to_decimal(amount).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
        item = MoneyMetric(
            key=key,
            amount=dec,
            currency=currency,
            label=label.strip(),
            unit_suffix=unit_suffix,
        )
        self.money[key] = item
        return item

    def add_metric(
        self,
        key: str,
        value: Decimal | int | str,
        *,
        unit: str = "",
        label: str,
    ) -> ScalarMetric:
        self._reserve_key(key)
        dec = to_decimal(value)
        item = ScalarMetric(key=key, value=dec, unit=unit, label=label.strip())
        self.metrics[key] = item
        return item

    def add_series(
        self,
        key: str,
        points: list[tuple[str, Decimal | int | str]],
    ) -> None:
        self._reserve_key(key)
        if not points:
            raise ValueError(f"series {key!r} cannot be empty")
        self.series[key] = [(label, to_decimal(val)) for label, val in points]

    def add_invariant(self, name: str, predicate: Callable[[SsotRegistry], bool]) -> None:
        _validate_id(name)
        self._invariants.append((name, predicate))

    def value(self, key: str) -> Decimal:
        """Look up the exact ``Decimal`` value of a money or scalar metric."""
        if key in self.money:
            return self.money[key].amount
        if key in self.metrics:
            return self.metrics[key].value
        raise KeyError(f"unknown numeric SSOT metric {key!r}")

    def verify_invariants(self) -> int:
        """Evaluate every registered invariant, raising ``InvariantError`` on failure."""
        for name, predicate in self._invariants:
            if not predicate(self):
                raise InvariantError(f"SSOT invariant failed: {name}")
        return len(self._invariants)
