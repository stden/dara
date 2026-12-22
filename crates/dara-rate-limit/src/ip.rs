//! Trusted-proxy client IP extraction and canonical bucket-key formatting.

use std::{
    fmt,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
};

use http::HeaderMap;
use serde::{Deserialize, Serialize};

use crate::network::IpNetwork;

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
///
/// The same rule identifies proxy hops inside `X-Forwarded-For`: the chain is read from the
/// newest entry backwards, trusted hops are skipped, and the first untrusted entry is the client.
/// When every hop is trusted, the oldest (leftmost) entry is the client.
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
    /// No individual `X-Forwarded-For` hop is trusted, so its newest entry is the client.
    ForwardedHeadersOnly,
    /// Trust forwarded headers when the normalized TCP peer lies inside one of these CIDR blocks.
    Networks(Vec<IpNetwork>),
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
            Self::Networks(networks) => networks.iter().any(|net| net.contains(normalized)),
        }
    }

    /// Check whether `ip`, found inside `X-Forwarded-For`, is a proxy hop to skip.
    fn is_trusted_hop(&self, ip: IpAddr) -> bool {
        !matches!(self, Self::ForwardedHeadersOnly) && self.is_trusted_peer(ip)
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

/// Forwarded client-IP header consulted by a [`ClientIpPolicy`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ForwardedHeader {
    /// `X-Real-IP`: one address set by the reverse proxy.
    XRealIp,
    /// `CF-Connecting-IP`: one address set by the Cloudflare edge. Trust it only when every
    /// trusted peer is a Cloudflare range or a proxy that overwrites the header.
    CfConnectingIp,
    /// `X-Forwarded-For`: comma-separated hop chain, newest entry last.
    XForwardedFor,
}

impl ForwardedHeader {
    /// Lowercase HTTP header name.
    #[must_use]
    pub const fn header_name(self) -> &'static str {
        match self {
            Self::XRealIp => "x-real-ip",
            Self::CfConnectingIp => "cf-connecting-ip",
            Self::XForwardedFor => "x-forwarded-for",
        }
    }

    fn client_ip(self, headers: &HeaderMap, trust: &ProxyTrust) -> Option<IpAddr> {
        match self {
            Self::XRealIp | Self::CfConnectingIp => single_ip(headers, self.header_name()),
            Self::XForwardedFor => forwarded_for_client(headers, trust),
        }
    }
}

/// Headers consulted by [`extract_client_ip`] and by [`ClientIpPolicy::new`].
const DEFAULT_HEADERS: [ForwardedHeader; 2] =
    [ForwardedHeader::XRealIp, ForwardedHeader::XForwardedFor];

/// Proxy trust plus the ordered forwarded headers used to find the client address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientIpPolicy {
    trust: ProxyTrust,
    headers: Vec<ForwardedHeader>,
}

impl ClientIpPolicy {
    /// Policy reading `X-Real-IP`, then `X-Forwarded-For`, from peers that `trust` accepts.
    #[must_use]
    pub fn new(trust: ProxyTrust) -> Self {
        Self {
            trust,
            headers: DEFAULT_HEADERS.to_vec(),
        }
    }

    /// Replace the forwarded headers, consulted in the given order; an empty list uses the peer only.
    #[must_use]
    pub fn with_headers(mut self, headers: impl IntoIterator<Item = ForwardedHeader>) -> Self {
        self.headers = headers.into_iter().collect();
        self
    }

    /// Borrow the proxy trust rule.
    #[must_use]
    pub const fn trust(&self) -> &ProxyTrust {
        &self.trust
    }

    /// Borrow the forwarded headers in lookup order.
    #[must_use]
    pub fn headers(&self) -> &[ForwardedHeader] {
        &self.headers
    }

    /// Extract the normalized [`ClientIp`] from an optional TCP peer and the request headers.
    #[must_use]
    pub fn extract(&self, peer: Option<SocketAddr>, headers: &HeaderMap) -> Option<ClientIp> {
        resolve_client_ip(peer, headers, &self.trust, &self.headers)
    }
}

impl From<ProxyTrust> for ClientIpPolicy {
    fn from(trust: ProxyTrust) -> Self {
        Self::new(trust)
    }
}

/// Parse a header that must carry exactly one address; repeated field lines are ambiguous.
fn single_ip(headers: &HeaderMap, name: &str) -> Option<IpAddr> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?;
    if values.next().is_some() {
        return None;
    }
    value.to_str().ok()?.trim().parse().ok()
}

/// Walk `X-Forwarded-For` from the newest entry, skipping trusted proxy hops.
///
/// Repeated field lines form one list in field order. An unparseable entry reached before the
/// client stops the walk, because nothing older than it can be trusted.
fn forwarded_for_client(headers: &HeaderMap, trust: &ProxyTrust) -> Option<IpAddr> {
    let lines = headers
        .get_all(ForwardedHeader::XForwardedFor.header_name())
        .iter()
        .rev();
    let mut client = None;
    for entry in lines.flat_map(|line| line.to_str().unwrap_or_default().rsplit(',')) {
        let hop = normalize_ip(entry.trim().parse::<IpAddr>().ok()?);
        client = Some(hop);
        if !trust.is_trusted_hop(hop) {
            break;
        }
    }
    client
}

fn resolve_client_ip(
    peer: Option<SocketAddr>,
    headers: &HeaderMap,
    trust: &ProxyTrust,
    order: &[ForwardedHeader],
) -> Option<ClientIp> {
    let forwarded = || {
        order
            .iter()
            .find_map(|header| header.client_ip(headers, trust))
            .map(ClientIp::new)
    };
    match peer {
        Some(addr) if trust.is_trusted_peer(addr.ip()) => {
            forwarded().or(Some(ClientIp::new(addr.ip())))
        }
        Some(addr) => Some(ClientIp::new(addr.ip())),
        None if matches!(trust, ProxyTrust::ForwardedHeadersOnly) => forwarded(),
        None => None,
    }
}

/// Extract the normalized [`ClientIp`] from optional TCP peer `SocketAddr` and HTTP headers.
///
/// Reads `X-Real-IP`, then `X-Forwarded-For`; use [`ClientIpPolicy`] to choose other headers.
#[must_use]
pub fn extract_client_ip(
    peer: Option<SocketAddr>,
    headers: &HeaderMap,
    trust: &ProxyTrust,
) -> Option<ClientIp> {
    resolve_client_ip(peer, headers, trust, &DEFAULT_HEADERS)
}
