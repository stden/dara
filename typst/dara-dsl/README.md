# dara-dsl (Typst)

Reusable, anonymized Typst document components designed to pair with `dara-ssot` (`ssot.typ`):

- `section-header(kicker, title)`
- `metric-card(title, value, subtitle: none, accent: rgb("#1d4ed8"))`
- `metric-grid(columns: 3, ..cards)`
- `data-table(headers, rows, align-cols: auto)`
- `callout(kind: "info", title: none, body)` (`"info"`, `"tip"`, `"warning"`, `"critical"`)
- `process-flow(..steps)`

## Compile the Synthetic Acme Corp Showcase

```bash
uv run --directory python/dara-ssot dara-ssot \
  --registry examples/acme_registry.py \
  --out-dir ../../typst/dara-dsl/examples/generated

typst compile --root typst/dara-dsl \
  typst/dara-dsl/examples/acme-report.typ \
  /tmp/acme-report.pdf
```
