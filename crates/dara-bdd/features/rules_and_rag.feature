Feature: Deterministic Markdown RAG chunking and pricing DSL evaluation

  Scenario: Structural Markdown chunking generates deterministic UUID v5 IDs
    Given a Markdown document at "docs/guide.md" with two headed sections
    When I chunk the document twice with max_chars 120 and overlap 20
    Then both runs yield identical chunk count, headings, content hashes, and point IDs

  Scenario: Pricing ruleset validates embedded examples and generates JS ESM
    Given the embedded pricing ruleset definition
    When I verify all golden examples and evaluate 25 seats on an annual plan
    Then all 8 examples pass and effective discount is 2000 bps
    When I generate JavaScript ESM code from the ruleset
    Then the emitted module exports "netSubscriptionCents"
