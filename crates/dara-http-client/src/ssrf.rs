//! SSRF-safe URL and IP address validation helpers for outbound HTTP requests.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use thiserror::Error;
use url::{Host, Url};

use crate::{HttpClientConfig, HttpClientError};

/// Errors produced when validating an outbound URL or resolved IP against [`SsrfPolicy`].
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SsrfError {
    /// Input string is not a syntactically valid absolute URL.
    #[error("invalid URL: {0}")]
    InvalidUrl(String),
    /// URL scheme is disallowed by the active policy.
    #[error("disallowed URL scheme '{0}'")]
    DisallowedScheme(String),
    /// URL carries embedded username or password credentials.
    #[error("URL must not contain embedded credentials")]
    EmbeddedCredentials,
    /// Hostname matches a blocked local/internal suffix.
    #[error("blocked hostname '{0}'")]
    BlockedHost(String),
    /// Resolved or literal IP address is non-global (loopback, private, link-local, etc.).
    #[error("blocked non-global IP address {0}")]
    BlockedIp(IpAddr),
    /// DNS lookup failed or yielded no addresses.
    #[error("DNS resolution failed for '{host}': {reason}")]
    DnsResolution { host: String, reason: String },
}

/// Policy controlling which URLs and resolved IP addresses are permitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SsrfPolicy {
    /// When `true`, reject plain `http://` URLs and allow only `https://`.
    pub https_only: bool,
    /// Allow loopback targets (`127.0.0.0/8`, `::1`, `localhost`) for hermetic tests.
    pub allow_loopback: bool,
    /// Maximum HTTP redirects followed when using [`build_ssrf_safe_client`].
    pub max_redirects: usize,
}

impl Default for SsrfPolicy {
    fn default() -> Self {
        Self {
            https_only: false,
            allow_loopback: false,
            max_redirects: 5,
        }
    }
}

impl SsrfPolicy {
    /// Require `https://` URLs and block all non-global IPs.
    #[must_use]
    pub const fn strict_https() -> Self {
        Self {
            https_only: true,
            allow_loopback: false,
            max_redirects: 5,
        }
    }

    /// Override whether only `https://` is accepted.
    #[must_use]
    pub const fn with_https_only(mut self, https_only: bool) -> Self {
        self.https_only = https_only;
        self
    }

    /// Override whether loopback hosts/IPs are permitted.
    #[must_use]
    pub const fn with_allow_loopback(mut self, allow_loopback: bool) -> Self {
        self.allow_loopback = allow_loopback;
        self
    }

    /// Override the maximum number of HTTP redirects followed.
    #[must_use]
    pub const fn with_max_redirects(mut self, max_redirects: usize) -> Self {
        self.max_redirects = max_redirects;
        self
    }
}

const fn is_non_global_v4(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    let is_cgnat = octets[0] == 100 && (octets[1] & 0b1100_0000) == 64;
    let is_benchmark = octets[0] == 198 && (octets[1] == 18 || octets[1] == 19);
    let is_reserved = octets[0] >= 240;
    ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_unspecified()
        || ip.is_multicast()
        || is_cgnat
        || is_benchmark
        || is_reserved
}

const fn is_non_global_v6(ip: Ipv6Addr) -> bool {
    if let Some(mapped) = ip.to_ipv4_mapped() {
        return is_non_global_v4(mapped);
    }
    let seg0 = ip.segments()[0];
    let is_ula = (seg0 & 0xfe00) == 0xfc00;
    let is_link_local = (seg0 & 0xffc0) == 0xfe80;
    let is_doc = seg0 == 0x2001 && ip.segments()[1] == 0x0db8;
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || is_ula
        || is_link_local
        || is_doc
}

/// Return `true` if `ip` belongs to a non-global range (loopback, private, link-local,
/// CGNAT, ULA, documentation, broadcast, unspecified, multicast, or IPv4-mapped non-global).
#[must_use]
pub const fn is_non_global_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_non_global_v4(v4),
        IpAddr::V6(v6) => is_non_global_v6(v6),
    }
}

/// Validate a single [`IpAddr`] against `policy`.
pub fn validate_ip(ip: IpAddr, policy: &SsrfPolicy) -> Result<(), SsrfError> {
    if policy.allow_loopback && ip.is_loopback() {
        return Ok(());
    }
    if is_non_global_ip(ip) {
        return Err(SsrfError::BlockedIp(ip));
    }
    Ok(())
}

fn is_blocked_hostname(host: &str) -> bool {
    let lower = host.trim_end_matches('.').to_ascii_lowercase();
    lower == "localhost"
        || lower.ends_with(".localhost")
        || lower.ends_with(".local")
        || lower.ends_with(".internal")
        || lower.ends_with(".localdomain")
}

fn validate_host(host: Host<&str>, policy: &SsrfPolicy) -> Result<(), SsrfError> {
    match host {
        Host::Ipv4(v4) => validate_ip(IpAddr::V4(v4), policy),
        Host::Ipv6(v6) => validate_ip(IpAddr::V6(v6), policy),
        Host::Domain(domain) => {
            let is_localhost = domain.eq_ignore_ascii_case("localhost");
            if !(policy.allow_loopback && is_localhost) && is_blocked_hostname(domain) {
                return Err(SsrfError::BlockedHost(domain.to_string()));
            }
            Ok(())
        }
    }
}

/// Parse and statically validate an outbound URL against `policy` without performing DNS lookup.
pub fn validate_url(raw: &str, policy: &SsrfPolicy) -> Result<Url, SsrfError> {
    let parsed = Url::parse(raw.trim()).map_err(|e| SsrfError::InvalidUrl(e.to_string()))?;
    let scheme = parsed.scheme();
    let allowed_scheme = if policy.https_only {
        scheme == "https"
    } else {
        scheme == "http" || scheme == "https"
    };
    if !allowed_scheme {
        return Err(SsrfError::DisallowedScheme(scheme.to_string()));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(SsrfError::EmbeddedCredentials);
    }
    parsed
        .host()
        .map(|host| validate_host(host, policy))
        .transpose()?;
    Ok(parsed)
}

/// Validate a non-empty list of resolved IP addresses against `policy`.
pub fn validate_resolved_ips(
    host: &str,
    ips: Vec<IpAddr>,
    policy: &SsrfPolicy,
) -> Result<Vec<IpAddr>, SsrfError> {
    if ips.is_empty() {
        return Err(SsrfError::DnsResolution {
            host: host.to_string(),
            reason: "no addresses returned".to_string(),
        });
    }
    for &ip in &ips {
        validate_ip(ip, policy)?;
    }
    Ok(ips)
}

/// Validate `raw` statically, resolve its DNS addresses, and verify every returned IP against `policy`.
pub async fn resolve_and_validate_url(
    raw: &str,
    policy: &SsrfPolicy,
) -> Result<(Url, Vec<IpAddr>), SsrfError> {
    let parsed = validate_url(raw, policy)?;
    let port = parsed.port_or_known_default().unwrap_or(80);
    let host_str = parsed.host_str().unwrap_or_default().to_string();
    let addrs = tokio::net::lookup_host((host_str.as_str(), port))
        .await
        .map_err(|e| SsrfError::DnsResolution {
            host: host_str.clone(),
            reason: e.to_string(),
        })?;
    validate_resolved_ips(&host_str, addrs.map(|s| s.ip()).collect(), policy)
        .map(|ips| (parsed, ips))
}

/// Build a [`reqwest::Client`] whose redirect policy re-validates every redirect target against `policy`.
pub fn build_ssrf_safe_client(
    config: &HttpClientConfig,
    policy: SsrfPolicy,
) -> Result<reqwest::Client, HttpClientError> {
    let redirect = reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= policy.max_redirects {
            return attempt.error("too many redirects");
        }
        match validate_url(attempt.url().as_str(), &policy) {
            Ok(_) => attempt.follow(),
            Err(err) => attempt.error(err),
        }
    });
    reqwest::Client::builder()
        .timeout(config.timeout)
        .connect_timeout(config.connect_timeout)
        .user_agent(&config.user_agent)
        .default_headers(config.default_headers.clone())
        .redirect(redirect)
        .build()
        .map_err(HttpClientError::from)
}
