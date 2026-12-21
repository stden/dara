//! Trusted-proxy client IP extraction and canonical bucket-key formatting.

use std::{
    fmt,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
};

use http::HeaderMap;
use serde::{Deserialize, Serialize};

/// Normalized client IP address (`::ffff:a.b.c.d` unwrapped to IPv4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ClientIp(IpAddr);

impl ClientIp {
    /// Wrap and normalize an [`IpAddr`].
    #[must_use]
    pub const fn new(ip: IpAddr) -> Self {
        Self(normalize_ip(ip))
    }

    /// Borrow the underlying [`IpAddr`].
    #[must_use]
    pub const fn as_ip(self) -> IpAddr {
        self.0
    }

    /// Compute the rate-limit bucket key, optionally grouping IPv6 hosts by `/64` prefix.
    #[must_use]
    pub fn bucket_key(self, ipv6_prefix_grouping: bool) -> String {
        if ipv6_prefix_grouping {
            if let IpAddr::V6(v6) = self.0 {
                let s = v6.segments();
                return format!("{:04x}:{:04x}:{:04x}:{:04x}::/64", s[0], s[1], s[2], s[3]);
            }
        }
        self.0.to_string()
    }
}

impl From<IpAddr> for ClientIp {
    fn from(ip: IpAddr) -> Self {
        Self::new(ip)
    }
}

impl fmt::Display for ClientIp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Strategy determining when forwarded client-IP headers (`X-Real-IP`, `X-Forwarded-For`) are trusted.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ProxyTrust {
    /// Never trust forwarded headers; rely solely on peer `SocketAddr`.
    #[default]
    None,
    /// Trust forwarded headers only when the TCP peer is loopback (`127.0.0.1` / `::1`).
    LoopbackOnly,
    /// Trust forwarded headers when the TCP peer is loopback or RFC 1918 / RFC 4193 private space.
    PrivateAndLoopback,
    /// Trust forwarded headers only when the normalized TCP peer matches an explicit allowlist.
    Explicit(Vec<IpAddr>),
    /// Trust `X-Real-IP` / `X-Forwarded-For` even when `ConnectInfo<SocketAddr>` is absent.
    ///
    /// Use only behind a reverse proxy when `ConnectInfo` is not wired into the Axum service.
    ForwardedHeadersOnly,
}

impl ProxyTrust {
    /// Check whether TCP peer `ip` is authorized to assert forwarded client IP headers.
    #[must_use]
    pub fn is_trusted_peer(&self, ip: IpAddr) -> bool {
        let normalized = normalize_ip(ip);
        match self {
            Self::None => false,
            Self::LoopbackOnly => normalized.is_loopback(),
            Self::PrivateAndLoopback => is_private_or_loopback(normalized),
            Self::Explicit(list) => list
                .iter()
                .any(|allowed| normalize_ip(*allowed) == normalized),
            Self::ForwardedHeadersOnly => true,
        }
    }
}

/// Convert IPv4-mapped IPv6 addresses (`::ffff:203.0.113.5`) into `IpAddr::V4`.
#[must_use]
pub const fn normalize_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                IpAddr::V4(v4)
            } else {
                IpAddr::V6(v6)
            }
        }
        IpAddr::V4(v4) => IpAddr::V4(v4),
    }
}

fn is_private_v4(v4: Ipv4Addr) -> bool {
    let [a, b, ..] = v4.octets();
    v4.is_loopback() || a == 10 || (a == 172 && (16..=31).contains(&b)) || (a == 192 && b == 168)
}

fn is_private_v6(v6: Ipv6Addr) -> bool {
    v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00
}

fn is_private_or_loopback(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_private_v4(v4),
        IpAddr::V6(v6) => is_private_v6(v6),
    }
}

fn parse_forwarded_ip(headers: &HeaderMap) -> Option<ClientIp> {
    if let Some(ip) = headers
        .get("x-real-ip")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<IpAddr>().ok())
    {
        return Some(ClientIp::new(ip));
    }
    headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.rsplit(',').next())
        .and_then(|entry| entry.trim().parse::<IpAddr>().ok())
        .map(ClientIp::new)
}

/// Extract the normalized [`ClientIp`] from optional TCP peer `SocketAddr` and HTTP headers.
#[must_use]
pub fn extract_client_ip(
    peer: Option<SocketAddr>,
    headers: &HeaderMap,
    trust: &ProxyTrust,
) -> Option<ClientIp> {
    match peer {
        Some(addr) => {
            if trust.is_trusted_peer(addr.ip()) {
                if let Some(forwarded) = parse_forwarded_ip(headers) {
                    return Some(forwarded);
                }
            }
            Some(ClientIp::new(addr.ip()))
        }
        None => {
            if matches!(trust, ProxyTrust::ForwardedHeadersOnly) {
                parse_forwarded_ip(headers)
            } else {
                None
            }
        }
    }
}
