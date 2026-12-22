//! CIDR network blocks used to recognise trusted reverse proxies.

use std::{
    fmt,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    str::FromStr,
};

use crate::{ip::normalize_ip, limiter::RateLimitError};

/// CIDR block such as `10.0.0.0/8` or `2001:db8::/32`.
///
/// A bare address parses as a single-host block (`/32` or `/128`). IPv4-mapped IPv6 addresses
/// are unwrapped to IPv4, so their prefix length must be an IPv4 one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IpNetwork {
    network: IpAddr,
    prefix_len: u8,
}

impl IpNetwork {
    /// Build a block from `addr` and `prefix_len`, clearing the host bits of `addr`.
    pub fn try_new(addr: IpAddr, prefix_len: u8) -> Result<Self, RateLimitError> {
        let addr = normalize_ip(addr);
        let max_len = max_prefix_len(addr);
        if prefix_len > max_len {
            return Err(RateLimitError::InvalidConfig(format!(
                "prefix length {prefix_len} exceeds {max_len} for {addr}"
            )));
        }
        Ok(Self {
            network: mask(addr, prefix_len),
            prefix_len,
        })
    }

    /// Network address with all host bits cleared.
    #[must_use]
    pub const fn network(&self) -> IpAddr {
        self.network
    }

    /// Number of leading bits that identify the network.
    #[must_use]
    pub const fn prefix_len(&self) -> u8 {
        self.prefix_len
    }

    /// Check whether `ip` (IPv4-mapped addresses unwrapped) lies inside this block.
    #[must_use]
    pub fn contains(&self, ip: IpAddr) -> bool {
        mask(normalize_ip(ip), self.prefix_len) == self.network
    }
}

impl From<IpAddr> for IpNetwork {
    fn from(ip: IpAddr) -> Self {
        let network = normalize_ip(ip);
        Self {
            network,
            prefix_len: max_prefix_len(network),
        }
    }
}

impl FromStr for IpNetwork {
    type Err = RateLimitError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let trimmed = raw.trim();
        let (addr, prefix) = match trimmed.split_once('/') {
            Some((addr, prefix)) => (addr, Some(prefix)),
            None => (trimmed, None),
        };
        let addr: IpAddr = addr.trim().parse().map_err(|_| invalid_network(trimmed))?;
        match prefix {
            Some(prefix) => prefix
                .trim()
                .parse::<u8>()
                .map_err(|_| invalid_network(trimmed))
                .and_then(|prefix_len| Self::try_new(addr, prefix_len)),
            None => Ok(Self::from(addr)),
        }
    }
}

impl fmt::Display for IpNetwork {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.network, self.prefix_len)
    }
}

fn invalid_network(raw: &str) -> RateLimitError {
    RateLimitError::InvalidConfig(format!("invalid CIDR network '{raw}'"))
}

const fn max_prefix_len(ip: IpAddr) -> u8 {
    match ip {
        IpAddr::V4(_) => 32,
        IpAddr::V6(_) => 128,
    }
}

/// Keep the first `prefix_len` bits of `ip`; a longer prefix than the family allows keeps all.
fn mask(ip: IpAddr, prefix_len: u8) -> IpAddr {
    let prefix_len = u32::from(prefix_len);
    match ip {
        IpAddr::V4(v4) => {
            let host_bits = 32u32.saturating_sub(prefix_len);
            let netmask = u32::MAX.checked_shl(host_bits).unwrap_or(0);
            IpAddr::V4(Ipv4Addr::from(u32::from(v4) & netmask))
        }
        IpAddr::V6(v6) => {
            let host_bits = 128u32.saturating_sub(prefix_len);
            let netmask = u128::MAX.checked_shl(host_bits).unwrap_or(0);
            IpAddr::V6(Ipv6Addr::from(u128::from(v6) & netmask))
        }
    }
}
