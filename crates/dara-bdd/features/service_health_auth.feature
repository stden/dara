Feature: Service health probes, bearer authentication, and RFC 9457 error formatting

  Scenario: Healthy probes report 200 OK on health, live, and readyz
    Given a service router named "acme-api" with critical database health set to true
    When I send a GET request to "/health"
    Then the HTTP response status is 200
    And the JSON field "status" equals "ok"
    When I send a GET request to "/live"
    Then the HTTP response status is 200
    And the JSON field "status" equals "alive"
    When I send a GET request to "/readyz"
    Then the HTTP response status is 200
    And the JSON field "ready" is true

  Scenario: Failing critical dependency degrades readyz to 503 Service Unavailable
    Given a service router named "acme-api" with critical database health set to false
    When I send a GET request to "/readyz"
    Then the HTTP response status is 503
    And the JSON field "ready" is false

  Scenario: Constant-time BearerAuth rejects invalid credentials with RFC 9457 ProblemDetails and accepts valid ones
    Given a bearer-protected route requiring secret "synthetic-bearer-token" for subject "alice"
    When I request the protected endpoint without credentials
    Then the HTTP response status is 401
    And the JSON field "status" equals 401
    When I request the protected endpoint with bearer "synthetic-bearer-token"
    Then the HTTP response status is 200
    And the JSON field "subject" equals "alice"
