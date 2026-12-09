# dara-config

Typed environment configuration and validated TCP bind address helpers (`HttpServerConfig`, `Port`, `ConfigError`) for Rust services.

## Example

```rust
use dara_config::{HttpServerConfig, Port, required_var_from};

let env = |key: &str| match key {
    "DATABASE_URL" => Ok(Some("postgres://alice@localhost:5432/acme".to_string())),
    "SERVER_ADDR" => Ok(Some("127.0.0.1:8080".to_string())),
    _ => Ok(None),
};

let db_url = required_var_from("DATABASE_URL", env)?;
let server = HttpServerConfig::from_provider(env)?;
assert_eq!(db_url, "postgres://alice@localhost:5432/acme");
assert_eq!(server.port, Port::try_new(8080)?);
assert_eq!(server.address(), "127.0.0.1:8080");
# Ok::<(), dara_config::ConfigError>(())
```
