Feature: Streamable HTTP MCP server, HTTP rate limiting, and notification fan-out

  Scenario: Streamable HTTP MCP server initializes session and invokes registered tool
    Given an MCP server named "acme-tools" with tool "echo_note"
    When a client posts JSON-RPC initialize and invokes "echo_note" with message "Alice check"
    Then the MCP HTTP response status is 200 and tool result contains "Alice check"

  Scenario: IP rate limiter enforces request quota with HTTP 429 ProblemDetails
    Given a rate-limited endpoint allowing 1 request per 60 seconds
    When the same client IP sends 2 requests in a row
    Then the first request succeeds with 200 and the second is rejected with 429

  Scenario: FanoutDispatcher delivers notification across in-memory channels
    Given a FanoutDispatcher with 2 in-memory channels
    When a warning notification "Lead Ready" is dispatched across all channels
    Then both channels succeed and record 1 notification
