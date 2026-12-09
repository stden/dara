Feature: Decimal-strict SSOT lifecycle, SVG generation, and drift/currency auditing

  Scenario: Emit deterministic JSON, Typst definitions, and SVG bar chart from an SSOT registry
    Given a Decimal SSOT registry in namespace "acme_bdd"
    When I register Acme billing facts, money metrics, scalar metrics, and series
    Then invariants pass and generated JSON, Typst, and SVG artifacts are consistent

  Scenario: CLI check mode detects artifact drift and hardcoded currency leaks
    Given emitted SSOT artifacts and a clean Typst document in a temporary directory
    When a hardcoded dollar figure is introduced into prose
    Then the currency scanner reports a leak and CLI check exits with status 1
