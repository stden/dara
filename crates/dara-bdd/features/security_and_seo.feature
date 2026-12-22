Feature: JWT auth, sanitization, SSRF guard, and technical SEO auditing
  Security primitives protect outbound HTTP requests, HTML/JSON-LD rendering,
  and HS256 JWT tokens while SEO auditors deterministically evaluate AI crawler policy.

  Scenario: HS256 JWT tokens verify claims and reject tampered signatures
    Given a JWT configuration with issuer "https://auth.example.test" and audience "acme-api"
    When I issue an access token for subject "user-77" with role "Admin"
    Then verifying the issued token returns subject "user-77" with role "admin"
    And verifying a tampered token is rejected

  Scenario: HTML and JSON-LD sanitizers neutralize script breakouts and SSRF blocks metadata IPs
    When I sanitize an untrusted script breakout payload for HTML and JSON-LD
    Then neither sanitized output contains a raw closing script tag
    And SSRF policy blocks "http://169.254.169.254/latest/meta-data/" while allowing "https://acme.example.com/docs"

  Scenario: Technical SEO auditor evaluates robots.txt AI crawlers and HTML metadata
    Given a robots.txt blocking "GPTBot" and allowing "ClaudeBot"
    When I audit AI crawlers on path "/docs"
    Then crawler "GPTBot" is disallowed and crawler "ClaudeBot" is allowed
