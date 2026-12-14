# dara-ssot

`Decimal`-strict Single Source of Truth (SSOT) registry in pure Python (`stdlib` only at runtime):

- Rejects `float` inputs with `TypeError` to prevent binary floating-point rounding drift in financial and operational documents
- Emits deterministic **`ssot.json`**, **`ssot.typ`** (Typst dictionary & lookup helpers), and dependency-free vector **`.svg`** bar charts
- Provides `--check` verification for numeric invariants, artifact byte-level freshness, and scanning `.typ` / `.md` prose for hardcoded currency literals outside SSOT

## Example

```python
from decimal import Decimal
from dara_ssot import SsotRegistry

reg = SsotRegistry(namespace="acme_fy26")
reg.add_fact("company_name", "Acme Corp")
reg.add_money("arr_q1", "120000.00", currency="USD", label="Q1 ARR")
reg.add_money("arr_q2", "155000.00", currency="USD", label="Q2 ARR")
reg.add_money(
    "arr_h1_total",
    Decimal("120000.00") + Decimal("155000.00"),
    currency="USD",
    label="H1 Combined ARR",
)
reg.add_invariant(
    "h1_sum_matches",
    lambda r: r.value("arr_q1") + r.value("arr_q2") == r.value("arr_h1_total"),
)
reg.verify_invariants()
```
