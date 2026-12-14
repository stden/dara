Feature: Remote MCP OAuth 2.1 lifecycle and WriteGuard protection

  Scenario: Client completes discovery, DCR, PKCE authorization, consent, token rotation, replay detection, and revocation
    Given an MCP OAuth server at "https://auth.example.test" with passphrase "synthetic-passphrase"
    When an MCP client registers redirect URI "https://client.example.com/callback"
    Then registration succeeds and returns a client ID
    When the client authorizes with PKCE S256 and operator approves consent
    Then an authorization code is issued
    When the client exchanges the authorization code with the PKCE verifier
    Then access and refresh tokens are returned
    When the client calls the protected MCP route with the access token
    Then the MCP call succeeds for subject "owner"
    When the client rotates the refresh token
    Then a new refresh token is issued and replaying the old refresh token fails with 400
    When the client revokes the active token
    Then calling the protected MCP route fails with 401

  Scenario: WriteGuard enforces explicit confirmation and sliding-window rate limits
    Given a WriteGuard allowing at most 2 operations per 60 seconds
    When a mutating payload "deploy update" is checked without confirmation
    Then WriteGuard rejects with ConfirmationRequired
    When 2 confirmed mutating payloads execute within the window
    Then both operations receive strictly increasing IDs and a 3rd operation is rejected with RateLimited
