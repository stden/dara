# dara-google-auth

Google service-account OAuth 2.0 JWT bearer flow (RFC 7523), shared by the `dara` Google API clients (`dara-gsheets`, `dara-gsc`):

- **Keys**: `ServiceAccountKey::from_json_str` / `from_file` parse Google Cloud JSON keys; `Debug` output never contains key material
- **Assertions**: `build_jwt_assertion` signs a one-hour RS256 assertion with `iss`, space-separated `scope`, `aud`, `iat`, `exp`, and the `kid` header
- **Exchange**: `exchange_token` posts the `urn:ietf:params:oauth:grant-type:jwt-bearer` grant and maps OAuth error bodies (`invalid_grant: ...`) to `GoogleAuthError::TokenExchange`
- **Caching**: `TokenProvider` shares one cache between clones, runs a single exchange for concurrent callers, and replaces a token `DEFAULT_REFRESH_MARGIN` (60 s, configurable) before it expires; `invalidate()` drops it, e.g. after a `401`
- **Testing**: `with_token_uri` points the exchange at a local mock server, and `AssertionKey::Hs256Secret` signs assertions without RSA keys

## Example

```rust,no_run
use std::path::Path;

use dara_google_auth::{Credentials, OAuthScope, ServiceAccountKey, TokenProvider};

#[tokio::main]
async fn main() -> Result<(), dara_google_auth::GoogleAuthError> {
    let key = ServiceAccountKey::from_file(Path::new("service-account.json"))?;
    let provider = TokenProvider::new(
        Credentials::service_account(key, vec![OAuthScope::webmasters_readonly()]),
        reqwest::Client::new(),
    );

    // Exchanged once, then served from the cache until shortly before expiry.
    let token = provider.access_token().await?;
    let response = reqwest::Client::new()
        .get("https://api.example.test/v1/resource")
        .bearer_auth(token.as_str())
        .send()
        .await?;
    println!("HTTP {}", response.status());
    Ok(())
}
```
