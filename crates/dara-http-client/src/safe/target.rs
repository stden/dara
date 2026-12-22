//! Static validation of user-supplied URLs and hostnames (no network access).

use std::net::{IpAddr, SocketAddr};

use thiserror::Error;
use url::{Host, Url};

use super::{ip::is_public_ip, AddressPolicy};

/// Longest accepted URL, in bytes.
pub const MAX_URL_LEN: usize = 2048;

/// Hostname suffixes that only resolve inside local or private networks.
const BLOCKED_SUFFIXES: [&str; 4] = [".localhost", ".local", ".internal", ".arpa"];

/// Reasons a URL or address is refused before any connection is attempted.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum UnsafeUrlError {
    /// The URL exceeds [`MAX_URL_LEN`].
    #[error("URL is {len} bytes long; the limit is {max}")]
    TooLong { len: usize, max: usize },
    /// The URL contains whitespace or control characters.
    #[error("URL contains whitespace or control characters")]
    InvalidCharacters,
    /// The URL is not an absolute URL.
    #[error("URL could not be parsed: {0}")]
    Parse(#[from] url::ParseError),
    /// The scheme is not `http` or `https`.
    #[error("scheme `{0}` is not allowed; use http or https")]
    Scheme(String),
    /// The URL embeds a username or password.
    #[error("URL must not contain user credentials")]
    Credentials,
    /// The port is not allowed by the [`AddressPolicy`].
    #[error("port {0} is not allowed; use 80 or 443")]
    Port(u16),
    /// The hostname is local, internal, or single-label.
    #[error("host `{0}` is local, internal, or single-label")]
    BlockedHost(String),
    /// The IP literal or a resolved address is not publicly routable.
    #[error("address {0} is not publicly routable")]
    NonPublicAddress(IpAddr),
}

/// Validated connection target of a URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Endpoint {
    /// IP literal host: connect directly.
    Addr(SocketAddr),
    /// Domain host that still needs a vetted DNS lookup.
    Domain { name: String, port: u16 },
}

/// Returns `true` for hostnames an outbound fetch must never target: empty or
/// single-label names (including `localhost`), names under `.localhost`, `.local`,
/// `.internal`, or `.arpa`, and IP literals that are not public.
///
/// Matching is case-insensitive and ignores a trailing dot.
#[must_use]
pub fn is_blocked_hostname(host: &str) -> bool {
    let name = host.trim_end_matches('.').to_ascii_lowercase();
    let unbracketed = name.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = unbracketed.parse::<IpAddr>() {
        return !is_public_ip(ip);
    }
    !name.contains('.') || BLOCKED_SUFFIXES.iter().any(|suffix| name.ends_with(suffix))
}

/// Parse and validate a user-supplied URL under [`AddressPolicy::PublicOnly`].
///
/// Accepts only absolute `http`/`https` URLs on ports 80 or 443, without
/// credentials, whose host is a public IP literal or a hostname that
/// [`is_blocked_hostname`] does not reject. DNS is not consulted: use
/// [`resolve_public`](super::resolve_public) or [`fetch`](super::fetch) for that.
pub fn validate_public_url(raw: &str) -> Result<Url, UnsafeUrlError> {
    validate_url(raw, AddressPolicy::PublicOnly)
}

/// Parse and validate a user-supplied URL under an explicit [`AddressPolicy`].
pub fn validate_url(raw: &str, policy: AddressPolicy) -> Result<Url, UnsafeUrlError> {
    let trimmed = raw.trim();
    if trimmed.len() > MAX_URL_LEN {
        return Err(UnsafeUrlError::TooLong {
            len: trimmed.len(),
            max: MAX_URL_LEN,
        });
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(UnsafeUrlError::InvalidCharacters);
    }
    let url = Url::parse(trimmed)?;
    check_url(&url, policy).map(|_| url)
}

/// Validate an already parsed URL and return where it may connect.
pub(crate) fn check_url(url: &Url, policy: AddressPolicy) -> Result<Endpoint, UnsafeUrlError> {
    let (Some(host), Some(default_port)) = (url.host(), default_port(url.scheme())) else {
        return Err(UnsafeUrlError::Scheme(url.scheme().to_string()));
    };
    if !url.username().is_empty() || url.password().is_some() {
        return Err(UnsafeUrlError::Credentials);
    }
    let port = url.port().unwrap_or(default_port);
    let endpoint = match host {
        Host::Domain(name) => check_domain(name, port, policy)?,
        Host::Ipv4(ip) => check_addr(IpAddr::V4(ip), port, policy)?,
        Host::Ipv6(ip) => check_addr(IpAddr::V6(ip), port, policy)?,
    };
    if !policy.allows_port(port) {
        return Err(UnsafeUrlError::Port(port));
    }
    Ok(endpoint)
}

fn default_port(scheme: &str) -> Option<u16> {
    match scheme {
        "http" => Some(80),
        "https" => Some(443),
        _ => None,
    }
}

fn check_domain(name: &str, port: u16, policy: AddressPolicy) -> Result<Endpoint, UnsafeUrlError> {
    let loopback_name = policy.allows_loopback() && is_localhost_name(name);
    if !loopback_name && is_blocked_hostname(name) {
        return Err(UnsafeUrlError::BlockedHost(name.to_string()));
    }
    Ok(Endpoint::Domain {
        name: name.to_string(),
        port,
    })
}

fn check_addr(ip: IpAddr, port: u16, policy: AddressPolicy) -> Result<Endpoint, UnsafeUrlError> {
    if !policy.allows_ip(ip) {
        return Err(UnsafeUrlError::NonPublicAddress(ip));
    }
    Ok(Endpoint::Addr(SocketAddr::new(ip, port)))
}

fn is_localhost_name(name: &str) -> bool {
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    name == "localhost" || name.ends_with(".localhost")
}
