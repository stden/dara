# dara-service

Production HTTP service primitives for Axum applications:

- Graceful `SIGINT` / `SIGTERM` server bootstrap (`serve`, `serve_with_connect_info`)
- `/health`, `/live`, and extensible `/readyz` dependency checks (`ReadinessRegistry`)
- RFC 9457 `ProblemDetails` (`application/problem+json`) and `ApiError`
- Non-leaking `CatchPanic` recovery and request body limits
- Idempotent `tracing-subscriber` setup and structured request logging middleware
- Constant-time `BearerAuth` middleware built on `subtle::ConstantTimeEq`

## Example

```rust,no_run
use axum::{routing::get, Router};
use dara_service::{
    catch_panic_layer, init_tracing, probes_router, serve_on_port, ApiError, ReadinessRegistry,
};

#[tokio::main]
async fn main() -> Result<(), dara_service::BootstrapError> {
    init_tracing();

    let readiness = ReadinessRegistry::new("acme-orders")
        .with_critical_check("database", || async { true });

    let app = Router::new()
        .route("/v1/orders", get(|| async { Err::<&str, _>(ApiError::not_found("order missing")) }))
        .merge(probes_router(readiness))
        .layer(catch_panic_layer());

    serve_on_port(app, 3000).await
}
```
