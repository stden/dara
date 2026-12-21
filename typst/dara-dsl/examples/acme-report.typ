#import "/dsl.typ": section-header, metric-card, metric-grid, data-table, callout, process-flow
#import "generated/ssot.typ": fact, money, money-label, metric, metric-label

#set page(paper: "a4", margin: (x: 18mm, y: 18mm))
#set text(size: 10pt)

#section-header(fact("company_name"), fact("report_period"))

All monetary and operational figures in this document are projected deterministically from the
`dara-ssot` Decimal registry without manual currency literals.

#v(6pt)
#metric-grid(
  columns: 3,
  metric-card(money-label("revenue_annual"), money("revenue_annual"), subtitle: "Audited SSOT total"),
  metric-card(metric-label("net_retention_pct"), metric("net_retention_pct"), subtitle: "Enterprise cohort"),
  metric-card(metric-label("uptime_pct"), metric("uptime_pct"), subtitle: fact("primary_domain")),
)

#v(10pt)
#section-header("Quarterly Breakdown", "Subscription Revenue Trajectory")

#data-table(
  ("Quarter", "Line Item", "Recognized Revenue"),
  (
    ("Q1", money-label("revenue_q1"), money("revenue_q1")),
    ("Q2", money-label("revenue_q2"), money("revenue_q2")),
    ("Q3", money-label("revenue_q3"), money("revenue_q3")),
    ("Q4", money-label("revenue_q4"), money("revenue_q4")),
    ("FY26", money-label("revenue_annual"), money("revenue_annual")),
  ),
)

#v(8pt)
#align(center, image("generated/quarterly-revenue-k.svg", width: 82%))

#v(8pt)
#callout(kind: "tip", title: "Zero-Drift Guarantee")[
  Standard self-serve seats bill at #money("tier_pro_monthly") across #metric("active_customers") active accounts.
  Running `dara-ssot --check` verifies invariants and blocks any manual currency literal in `.typ` files.
]

#v(8pt)
#process-flow(
  [Define `Decimal` facts in `dara-ssot`],
  [Emit `ssot.json`, `ssot.typ`, and `.svg`],
  [Compile Typst & enforce `--check` in CI],
)
