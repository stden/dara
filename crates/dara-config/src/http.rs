//! Validated TCP port and HTTP server bind address configuration.

use std::{fmt, net::SocketAddr, num::NonZeroU16};

use serde::{Deserialize, Serialize};

use crate::env::{env_lookup, optional_var_from, port_from, ConfigError};

/// Validated non-zero TCP port (`1..=65535`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Port(NonZeroU16);

impl Port {
    /// Default HTTP service port (`3000`).
    pub const DEFAULT: Self = match NonZeroU16::new(3000) {
        Some(v) => Self(v),
        None => unreachable!(),
    };

    /// Validate and construct a [`Port`] from a raw `u16`.
    ///
    /// Returns [`ConfigError::InvalidPort`] if `raw == 0`.
    pub fn try_new(raw: u16) -> Result<Self, ConfigError> {
        NonZeroU16::new(raw)
            .map(Self)
            .ok_or_else(|| ConfigError::InvalidPort {
                key: "PORT".to_string(),
                value: "0".to_string(),
            })
    }

    /// Return the underlying `u16` port value.
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0.get()
    }
}

impl Default for Port {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl fmt::Display for Port {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl From<Port> for u16 {
    fn from(port: Port) -> Self {
        port.get()
    }
}

/// HTTP server bind host and validated [`Port`].
///
/// Loaded from environment variables in priority order:
/// 1. `SERVER_ADDR` (`host:port` or `[ipv6]:port`)
/// 2. `LISTEN_ADDR` (`host:port` or `[ipv6]:port`)
/// 3. `HOST` (default `"0.0.0.0"`) + `PORT` (default `3000`)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpServerConfig {
    /// Interface address or hostname to bind.
    pub host: String,
    /// Validated non-zero TCP port.
    pub port: Port,
}

impl Default for HttpServerConfig {
    fn default() -> Self {
        Self {
            host: "0.0.0.0".to_string(),
            port: Port::DEFAULT,
        }
    }
}

impl HttpServerConfig {
    /// Construct an [`HttpServerConfig`] from a host and validated [`Port`].
    #[must_use]
    pub fn new(host: impl Into<String>, port: Port) -> Self {
        Self {
            host: host.into(),
            port,
        }
    }

    /// Construct an [`HttpServerConfig`] from a host and raw `u16` port (`1..=65535`).
    pub fn try_new(host: impl Into<String>, port: u16) -> Result<Self, ConfigError> {
        Ok(Self::new(host, Port::try_new(port)?))
    }

    /// Load configuration from process environment variables.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_provider(env_lookup)
    }

    /// Load configuration from an injectable lookup closure.
    pub fn from_provider<F>(mut get: F) -> Result<Self, ConfigError>
    where
        F: FnMut(&str) -> Result<Option<String>, ConfigError>,
    {
        if let Some(value) = optional_var_from("SERVER_ADDR", &mut get)? {
            return Self::parse_address("SERVER_ADDR", value);
        }
        if let Some(value) = optional_var_from("LISTEN_ADDR", &mut get)? {
            return Self::parse_address("LISTEN_ADDR", value);
        }

        let host = optional_var_from("HOST", &mut get)?.unwrap_or_else(|| "0.0.0.0".to_string());
        let port = port_from("PORT", Port::DEFAULT.get(), &mut get)?;
        Ok(Self { host, port })
    }

    /// Format as `"host:port"` (wrapping bare IPv6 literals in brackets).
    #[must_use]
    pub fn address(&self) -> String {
        if self.host.contains(':') && !self.host.starts_with('[') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    fn parse_address(key: &str, value: String) -> Result<Self, ConfigError> {
        if let Ok(addr) = value.parse::<SocketAddr>() {
            let port = Port::try_new(addr.port()).map_err(|_| ConfigError::InvalidAddress {
                key: key.to_string(),
                value: value.clone(),
            })?;
            return Ok(Self::new(addr.ip().to_string(), port));
        }

        let Some((raw_host, raw_port)) = value.rsplit_once(':') else {
            return Err(ConfigError::InvalidAddress {
                key: key.to_string(),
                value,
            });
        };

        let host = raw_host
            .trim()
            .trim_start_matches('[')
            .trim_end_matches(']')
            .trim()
            .to_string();
        if host.is_empty() {
            return Err(ConfigError::InvalidAddress {
                key: key.to_string(),
                value,
            });
        }

        let parsed_port =
            raw_port
                .trim()
                .parse::<u16>()
                .map_err(|_| ConfigError::InvalidAddress {
                    key: key.to_string(),
                    value: value.clone(),
                })?;
        let port = Port::try_new(parsed_port).map_err(|_| ConfigError::InvalidAddress {
            key: key.to_string(),
            value,
        })?;

        Ok(Self::new(host, port))
    }
}
