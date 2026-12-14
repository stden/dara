//! Environment variable lookup and typed parsing helpers.

use std::env;

use thiserror::Error;

use crate::http::Port;

/// Errors returned when loading or validating configuration values.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ConfigError {
    /// A required environment variable was not set.
    #[error("missing required environment variable: {0}")]
    MissingVar(String),
    /// An environment variable's value is not valid UTF-8.
    #[error("environment variable contains invalid unicode: {0}")]
    InvalidUnicode(String),
    /// An environment variable could not be parsed as a valid TCP port (1..=65535).
    #[error("invalid port in environment variable {key}: {value}")]
    InvalidPort { key: String, value: String },
    /// An environment variable could not be parsed as a valid `host:port` bind address.
    #[error("invalid address in environment variable {key}: {value}")]
    InvalidAddress { key: String, value: String },
    /// An environment variable failed typed or domain validation.
    #[error("invalid value in environment variable {key}: {reason}")]
    InvalidValue { key: String, reason: String },
}

/// Load a `.env` file from the current directory if present.
///
/// Missing `.env` files are silently ignored.
pub fn load_dotenv() {
    let _ = dotenvy::dotenv();
}

/// Look up an environment variable from [`std::env::var`].
pub fn env_lookup(key: &str) -> Result<Option<String>, ConfigError> {
    match env::var(key) {
        Ok(value) => Ok(Some(value)),
        Err(env::VarError::NotPresent) => Ok(None),
        Err(env::VarError::NotUnicode(_)) => Err(ConfigError::InvalidUnicode(key.to_string())),
    }
}

/// Read a required environment variable.
pub fn required_var(key: &str) -> Result<String, ConfigError> {
    required_var_from(key, env_lookup)
}

pub(crate) type LookupFn<'a> = dyn FnMut(&str) -> Result<Option<String>, ConfigError> + 'a;

/// Testable variant of [`required_var`] accepting a custom lookup closure.
pub fn required_var_from<F>(key: &str, mut get: F) -> Result<String, ConfigError>
where
    F: FnMut(&str) -> Result<Option<String>, ConfigError>,
{
    required_var_dyn(key, &mut get)
}

fn required_var_dyn(key: &str, get: &mut LookupFn<'_>) -> Result<String, ConfigError> {
    match get(key)? {
        Some(value) if !value.trim().is_empty() => Ok(value),
        _ => Err(ConfigError::MissingVar(key.to_string())),
    }
}

/// Read an optional environment variable, returning `Ok(None)` when unset or empty.
pub fn optional_var(key: &str) -> Result<Option<String>, ConfigError> {
    optional_var_from(key, env_lookup)
}

/// Testable variant of [`optional_var`] accepting a custom lookup closure.
pub fn optional_var_from<F>(key: &str, mut get: F) -> Result<Option<String>, ConfigError>
where
    F: FnMut(&str) -> Result<Option<String>, ConfigError>,
{
    optional_var_dyn(key, &mut get)
}

pub(crate) fn optional_var_dyn(
    key: &str,
    get: &mut LookupFn<'_>,
) -> Result<Option<String>, ConfigError> {
    get(key).map(|opt| opt.filter(|v| !v.is_empty()))
}

/// Read an optional environment variable or fall back to `default`.
pub fn optional_var_or(key: &str, default: impl Into<String>) -> Result<String, ConfigError> {
    optional_var_or_inner(key, default.into())
}

fn optional_var_or_inner(key: &str, default: String) -> Result<String, ConfigError> {
    optional_var(key).map(|opt| opt.unwrap_or(default))
}

/// Parse a validated [`Port`] (1..=65535) from `key`, returning `default` if unset.
pub fn port(key: &str, default: u16) -> Result<Port, ConfigError> {
    port_from(key, default, env_lookup)
}

/// Testable variant of [`port`] accepting a custom lookup closure.
pub fn port_from<F>(key: &str, default: u16, mut get: F) -> Result<Port, ConfigError>
where
    F: FnMut(&str) -> Result<Option<String>, ConfigError>,
{
    port_dyn(key, default, &mut get)
}

pub(crate) fn port_dyn(
    key: &str,
    default: u16,
    get: &mut LookupFn<'_>,
) -> Result<Port, ConfigError> {
    match optional_var_dyn(key, get)? {
        Some(raw) => {
            let parsed = raw
                .trim()
                .parse::<u16>()
                .map_err(|_| ConfigError::InvalidPort {
                    key: key.to_string(),
                    value: raw.clone(),
                })?;
            Port::try_new(parsed).map_err(|_| ConfigError::InvalidPort {
                key: key.to_string(),
                value: raw,
            })
        }
        None => Port::try_new(default).map_err(|_| ConfigError::InvalidPort {
            key: key.to_string(),
            value: default.to_string(),
        }),
    }
}

/// Parse a boolean environment variable (`true`/`1`/`yes` vs `false`/`0`/`no`).
pub fn bool_var(key: &str, default: bool) -> Result<bool, ConfigError> {
    bool_var_from(key, default, env_lookup)
}

/// Testable variant of [`bool_var`] accepting a custom lookup closure.
pub fn bool_var_from<F>(key: &str, default: bool, mut get: F) -> Result<bool, ConfigError>
where
    F: FnMut(&str) -> Result<Option<String>, ConfigError>,
{
    bool_var_dyn(key, default, &mut get)
}

fn bool_var_dyn(key: &str, default: bool, get: &mut LookupFn<'_>) -> Result<bool, ConfigError> {
    match optional_var_dyn(key, get)? {
        Some(raw) => match raw.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => Ok(true),
            "0" | "false" | "no" | "off" => Ok(false),
            _ => Err(ConfigError::InvalidValue {
                key: key.to_string(),
                reason: format!("expected boolean, got '{raw}'"),
            }),
        },
        None => Ok(default),
    }
}

/// Parse an unsigned 64-bit integer environment variable.
pub fn u64_var(key: &str, default: u64) -> Result<u64, ConfigError> {
    u64_var_from(key, default, env_lookup)
}

/// Testable variant of [`u64_var`] accepting a custom lookup closure.
pub fn u64_var_from<F>(key: &str, default: u64, mut get: F) -> Result<u64, ConfigError>
where
    F: FnMut(&str) -> Result<Option<String>, ConfigError>,
{
    u64_var_dyn(key, default, &mut get)
}

fn u64_var_dyn(key: &str, default: u64, get: &mut LookupFn<'_>) -> Result<u64, ConfigError> {
    match optional_var_dyn(key, get)? {
        Some(raw) => raw
            .trim()
            .parse::<u64>()
            .map_err(|_| ConfigError::InvalidValue {
                key: key.to_string(),
                reason: format!("expected unsigned integer, got '{raw}'"),
            }),
        None => Ok(default),
    }
}

/// Read the required `DATABASE_URL` variable.
pub fn database_url() -> Result<String, ConfigError> {
    required_var("DATABASE_URL")
}

/// Read a required API key variable by name (for example `"OPENAI_API_KEY"`).
pub fn api_key(key: &str) -> Result<String, ConfigError> {
    required_var(key)
}

/// Read the optional `REDIS_URL` variable.
pub fn redis_url() -> Result<Option<String>, ConfigError> {
    optional_var("REDIS_URL")
}
