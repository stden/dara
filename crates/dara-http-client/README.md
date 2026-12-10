# dara-http-client

Shared outbound HTTP transport primitives for the `dara` workspace:

- `HttpClientConfig` for pooling a single `reqwest::Client` across integrations (`dara-linear`, `dara-gsheets`, `dara-rag`, `dara-notify`, `dara-oidc`).
- `RetryPolicy` and `send_with_retry` honoring HTTP `Retry-After` and exponential backoff on transient `429`/`502`/`503`/`504` responses.
- `read_bounded_bytes` to cap untrusted upstream response payloads by byte count before deserialization.
- `inject_correlation_headers` for forwarding `x-request-id` and W3C `traceparent` headers.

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
