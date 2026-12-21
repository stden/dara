# dara-auth-jwt

HS256 JWT access/refresh token helpers, Axum Bearer extractors (`AuthUser`, `OptionalAuthUser`), and constant-time Telegram Login Widget HMAC-SHA256 verification.

## Example

```rust
use dara_auth_jwt::{create_access_token, verify_access_token, JwtConfig, JwtSecret};

let secret = JwtSecret::try_new("acme-jwt-signing-secret-32-bytes").unwrap();
let config = JwtConfig::try_new(secret, "https://auth.example.test", "acme-api").unwrap();
let token = create_access_token(&config, "user-42", Some("ada@example.test".into()), Some("admin".into())).unwrap();
let claims = verify_access_token(&config, &token).unwrap();
assert!(claims.has_role("admin"));
```
