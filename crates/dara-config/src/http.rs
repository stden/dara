//! Validated TCP port and HTTP server bind address configuration.

use std::{fmt, net::SocketAddr, num::NonZeroU16, str::FromStr};

use serde::{Deserialize, Serialize};

use crate::env::{env_lookup, optional_var_dyn, port_dyn, ConfigError, LookupFn};

/// Validated non-empty bind interface address or hostname (for example `"0.0.0.0"`, `"::1"`, or `"api.example.test"`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BindHost(String);

impl BindHost {
    /// Default wildcard IPv4 bind host (`"0.0.0.0"`).
    #[must_use]
    pub fn wildcard_v4() -> Self {
        Self("0.0.0.0".to_string())
    }

    /// Validate and construct a [`BindHost`] (trimming optional `[...]` brackets).
    pub fn try_new(raw: &str) -> Result<Self, ConfigError> {
        let host = raw
            .trim()
            .trim_start_matches('[')
            .trim_end_matches(']')
            .trim();
        if host.is_empty() {
            return Err(ConfigError::InvalidValue {
                key: "HOST".to_string(),
                reason: "bind host cannot be empty".to_string(),
            });
        }
        Ok(Self(host.to_string()))
    }

    /// Borrow the normalized host string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Returns `true` if this host contains `:` (bare IPv6 literal needing brackets in `host:port`).
    #[must_use]
    pub fn is_ipv6(&self) -> bool {
        self.0.contains(':')
    }
}

impl Default for BindHost {
    fn default() -> Self {
        Self::wildcard_v4()
    }
}

impl AsRef<str> for BindHost {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for BindHost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for BindHost {
    type Err = ConfigError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::try_new(s)
    }
}

/// Validated non-zero TCP port (`1..=65535`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Port(NonZeroU16);

impl Port {
    /// Default HTTP service port (`3000`).
    pub const DEFAULT: Self = Self(NonZeroU16::MIN.saturating_add(2999));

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
    /// Validated interface address or hostname to bind.
    pub host: BindHost,
    /// Validated non-zero TCP port.
    pub port: Port,
}

impl Default for HttpServerConfig {
    fn default() -> Self {
        Self {
            host: BindHost::default(),
            port: Port::DEFAULT,
        }
    }
}

impl HttpServerConfig {
    /// Construct an [`HttpServerConfig`] from a validated [`BindHost`] and [`Port`].
    #[must_use]
    pub const fn new(host: BindHost, port: Port) -> Self {
        Self { host, port }
    }

    /// Construct an [`HttpServerConfig`] from a raw host string and `u16` port (`1..=65535`).
    pub fn try_new(host: &str, port: u16) -> Result<Self, ConfigError> {
        Ok(Self::new(BindHost::try_new(host)?, Port::try_new(port)?))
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
        Self::from_provider_dyn(&mut get)
    }

    fn from_provider_dyn(get: &mut LookupFn<'_>) -> Result<Self, ConfigError> {
        if let Some(value) = optional_var_dyn("SERVER_ADDR", get)? {
            return Self::parse_address("SERVER_ADDR", value);
        }
        if let Some(value) = optional_var_dyn("LISTEN_ADDR", get)? {
            return Self::parse_address("LISTEN_ADDR", value);
        }

        let host = match optional_var_dyn("HOST", get)? {
            Some(raw) => BindHost::try_new(&raw)?,
            None => BindHost::default(),
        };
        let port = port_dyn("PORT", Port::DEFAULT.get(), get)?;
        Ok(Self { host, port })
    }

    /// Format as `"host:port"` (wrapping bare IPv6 literals in brackets).
    #[must_use]
    pub fn address(&self) -> String {
        if self.host.is_ipv6() {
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
            let host = BindHost(addr.ip().to_string());
            return Ok(Self::new(host, port));
        }

        let Some((raw_host, raw_port)) = value.rsplit_once(':') else {
            return Err(ConfigError::InvalidAddress {
                key: key.to_string(),
                value,
            });
        };

        let host = BindHost::try_new(raw_host).map_err(|_| ConfigError::InvalidAddress {
            key: key.to_string(),
            value: value.clone(),
        })?;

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
