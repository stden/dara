// Reusable Typst layout macros for SSOT-backed executive summaries and technical specs.

#let palette = (
  ink: rgb("#0f172a"),
  muted: rgb("#475569"),
  border: rgb("#cbd5e1"),
  surface: rgb("#f8fafc"),
  primary: rgb("#1d4ed8"),
  info-bg: rgb("#eff6ff"),
  info-fg: rgb("#1e40af"),
  tip-bg: rgb("#ecfdf5"),
  tip-fg: rgb("#065f46"),
  warn-bg: rgb("#fffbeb"),
  warn-fg: rgb("#92400e"),
  crit-bg: rgb("#fef2f2"),
  crit-fg: rgb("#991b1b"),
)

#let section-header(kicker, title) = block(below: 8pt)[
  #text(size: 8.5pt, weight: "bold", fill: palette.primary, tracking: 0.8pt, upper(kicker))
  #v(2pt)
  #text(size: 15pt, weight: "bold", fill: palette.ink, title)
]

#let metric-card(title, value, subtitle: none, accent: palette.primary) = box(
  width: 100%,
  inset: 10pt,
  radius: 6pt,
  fill: palette.surface,
  stroke: (
    left: 3pt + accent,
    top: 0.6pt + palette.border,
    right: 0.6pt + palette.border,
    bottom: 0.6pt + palette.border,
  ),
)[
  #text(size: 8.5pt, weight: "semibold", fill: palette.muted, title)
  #v(3pt)
  #text(size: 16pt, weight: "bold", fill: palette.ink, value)
  #if subtitle != none [
    #v(2pt)
    #text(size: 8pt, fill: palette.muted, subtitle)
  ]
]

#let metric-grid(columns: 3, ..cards) = {
  let cols = range(columns).map(_ => 1fr)
  grid(columns: cols, column-gutter: 8pt, row-gutter: 8pt, ..cards.pos())
}

#let data-table(headers, rows, align-cols: auto) = {
  let col-spec = range(headers.len()).map(_ => 1fr)
  table(
    columns: col-spec,
    align: align-cols,
    inset: (x: 8pt, y: 6pt),
    stroke: 0.5pt + palette.border,
    fill: (_, row) => if row == 0 { rgb("#e2e8f0") } else if calc.odd(row) { rgb("#ffffff") } else { palette.surface },
    ..headers.map(h => text(weight: "bold", size: 9pt, fill: palette.ink, h)),
    ..rows.flatten().map(cell => text(size: 9pt, fill: palette.ink, cell)),
  )
}

#let callout(kind: "info", title: none, body) = {
  let (bg, fg, label) = if kind == "tip" {
    (palette.tip-bg, palette.tip-fg, "TIP")
  } else if kind == "warning" {
    (palette.warn-bg, palette.warn-fg, "WARNING")
  } else if kind == "critical" {
    (palette.crit-bg, palette.crit-fg, "CRITICAL")
  } else {
    (palette.info-bg, palette.info-fg, "NOTE")
  }

  block(
    width: 100%,
    inset: 10pt,
    radius: 5pt,
    fill: bg,
    stroke: (left: 3pt + fg),
  )[
    #text(size: 8.5pt, weight: "bold", fill: fg)[
      #if title != none [#label — #title] else [#label]
    ]
    #v(3pt)
    #text(size: 9.5pt, fill: palette.ink, body)
  ]
}

#let process-flow(..steps) = {
  let items = steps.pos()
  assert(items.len() > 0, message: "process-flow requires at least one step")
  let cols = range(items.len()).map(_ => 1fr)
  grid(
    columns: cols,
    column-gutter: 6pt,
    ..items.enumerate().map(((idx, label)) => box(
      width: 100%,
      inset: 8pt,
      radius: 5pt,
      fill: palette.surface,
      stroke: 0.6pt + palette.border,
    )[
      #text(size: 8pt, weight: "bold", fill: palette.primary)[STEP #(idx + 1)]
      #v(2pt)
      #text(size: 9pt, fill: palette.ink, label)
    ])
  )
}
