# dara-http-client

Shared outbound HTTP transport primitives for the `dara` workspace:

- `HttpClientConfig` for pooling a single `reqwest::Client` across integrations (`dara-linear`, `dara-gsheets`, `dara-rag`, `dara-notify`, `dara-oidc`).
- `RetryPolicy` and `send_with_retry` honoring HTTP `Retry-After` and exponential backoff on transient `429`/`502`/`503`/`504` responses.
- `read_bounded_bytes` to cap untrusted upstream response payloads by byte count before deserialization.
- `inject_correlation_headers` for forwarding `x-request-id` and W3C `traceparent` headers.
- `safe`: SSRF-safe fetching of user-supplied URLs (see below).

```rust,no_run
use std::time::Duration;
use dara_http_client::{HttpClientConfig, RetryPolicy};

let cfg = HttpClientConfig::new()
    .with_timeout(Duration::from_secs(15))
    .with_max_response_bytes(1024 * 1024);
let _client = cfg.build_client()?;
let _retry = RetryPolicy::default();
# Ok::<(), dara_http_client::HttpClientError>(())
```

## SSRF-safe fetching (`safe`)

`safe::fetch` retrieves a URL a user typed in without letting it reach internal services:

- `validate_url` / `validate_public_url`: absolute `http`/`https` only, no credentials, ports 80/443, at most 2048 bytes, no local, internal, or single-label hostnames (`is_blocked_hostname`), and IP literals must be public (`is_public_ip`, which also inspects IPv4-mapped, IPv4-compatible, NAT64, and 6to4 IPv6 addresses).
- `resolve_public`: resolves the host and fails unless every returned address is public; `fetch` pins the connection to exactly those addresses, so a later DNS answer cannot rebind it, and ignores proxy environment variables.
- Redirects (`301`, `302`, `303`, `307`, `308`) are followed manually and every `Location` is validated and resolved again; `Authorization`, `Cookie`, and `Proxy-Authorization` are dropped when the origin changes.
- `Limits` caps the body (`Oversize::Reject` or `Oversize::Truncate`), the redirect count, the connect time, and the whole exchange.

`AddressPolicy::PublicOnly` is the default. `AddressPolicy::AllowLoopback` additionally admits loopback addresses, `localhost`, and any port; it exists for tests against local servers and must not be used for production traffic.

```rust,no_run
use dara_http_client::safe::{fetch, FetchRequest, Limits, Oversize};

# async fn run() -> Result<(), dara_http_client::safe::SafeFetchError> {
let request = FetchRequest::get("https://example.com/").with_user_agent("acme-audit/1.0");
let limits = Limits {
    max_bytes: 512 * 1024,
    oversize: Oversize::Truncate,
    ..Limits::default()
};
let page = fetch(&request, &limits).await?;
println!("{} after {} redirects", page.status, page.redirect_chain.len());
# Ok(())
# }
```
