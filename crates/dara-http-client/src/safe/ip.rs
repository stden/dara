//! Classification of IP addresses that outbound requests may reach.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// IPv4 special-purpose blocks (IANA registry) that are not publicly routable.
const BLOCKED_V4: [(Ipv4Addr, u32); 14] = [
    (Ipv4Addr::new(0, 0, 0, 0), 8),       // "this network"
    (Ipv4Addr::new(10, 0, 0, 0), 8),      // private-use
    (Ipv4Addr::new(100, 64, 0, 0), 10),   // shared address space (carrier-grade NAT)
    (Ipv4Addr::new(127, 0, 0, 0), 8),     // loopback
    (Ipv4Addr::new(169, 254, 0, 0), 16),  // link-local, including cloud metadata endpoints
    (Ipv4Addr::new(172, 16, 0, 0), 12),   // private-use
    (Ipv4Addr::new(192, 0, 0, 0), 24),    // IETF protocol assignments
    (Ipv4Addr::new(192, 0, 2, 0), 24),    // documentation (TEST-NET-1)
    (Ipv4Addr::new(192, 88, 99, 0), 24),  // deprecated 6to4 relay anycast
    (Ipv4Addr::new(192, 168, 0, 0), 16),  // private-use
    (Ipv4Addr::new(198, 18, 0, 0), 15),   // benchmarking
    (Ipv4Addr::new(198, 51, 100, 0), 24), // documentation (TEST-NET-2)
    (Ipv4Addr::new(203, 0, 113, 0), 24),  // documentation (TEST-NET-3)
    (Ipv4Addr::new(224, 0, 0, 0), 3),     // multicast, reserved, and limited broadcast
];

/// Only IPv6 global unicast (`2000::/3`) can be public.
const GLOBAL_UNICAST_V6: (Ipv6Addr, u32) = (Ipv6Addr::new(0x2000, 0, 0, 0, 0, 0, 0, 0), 3);

/// Special-purpose blocks inside `2000::/3` that are not publicly routable.
const BLOCKED_V6: [(Ipv6Addr, u32); 3] = [
    (Ipv6Addr::new(0x2001, 0, 0, 0, 0, 0, 0, 0), 23), // IETF protocol assignments (incl. Teredo)
    (Ipv6Addr::new(0x2001, 0x0db8, 0, 0, 0, 0, 0, 0), 32), // documentation
    (Ipv6Addr::new(0x3fff, 0, 0, 0, 0, 0, 0, 0), 20), // documentation (RFC 9637)
];

/// Upper 96 bits of the NAT64 well-known prefix `64:ff9b::/96`.
const NAT64_PREFIX: u128 = 0x0064_ff9b_0000_0000_0000_0000;
/// Upper 16 bits of the 6to4 prefix `2002::/16`.
const SIX_TO_FOUR_PREFIX: u128 = 0x2002;

/// Returns `true` when `ip` is publicly routable and therefore safe to fetch.
///
/// Rejects every IPv4 and IPv6 special-purpose block (loopback, private, link-local,
/// carrier-grade NAT, documentation, benchmarking, multicast, reserved). IPv6 forms
/// that embed an IPv4 address (IPv4-mapped `::ffff:0:0/96`, IPv4-compatible `::/96`,
/// NAT64 `64:ff9b::/96`, and 6to4 `2002::/16`) are judged by the embedded address.
#[must_use]
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_ipv4(v4),
        IpAddr::V6(v6) => is_public_ipv6(v6),
    }
}

fn is_public_ipv4(ip: Ipv4Addr) -> bool {
    let bits = ip.to_bits();
    !BLOCKED_V4
        .iter()
        .any(|&(network, len)| bits & mask_v4(len) == network.to_bits())
}

fn is_public_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(embedded) = embedded_ipv4(ip) {
        return is_public_ipv4(embedded);
    }
    let bits = ip.to_bits();
    let in_block = |&(network, len): &(Ipv6Addr, u32)| bits & mask_v6(len) == network.to_bits();
    in_block(&GLOBAL_UNICAST_V6) && !BLOCKED_V6.iter().any(in_block)
}

/// Extract the IPv4 address carried inside an IPv6 transition address.
fn embedded_ipv4(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    let bits = ip.to_bits();
    let [_, _, a, b, c, d, .., w, x, y, z] = ip.octets();
    if matches!(bits >> 32, 0 | 0xffff | NAT64_PREFIX) {
        return Some(Ipv4Addr::new(w, x, y, z));
    }
    (bits >> 112 == SIX_TO_FOUR_PREFIX).then_some(Ipv4Addr::new(a, b, c, d))
}

fn mask_v4(len: u32) -> u32 {
    u32::MAX.checked_shl(32 - len).unwrap_or(0)
}

fn mask_v6(len: u32) -> u128 {
    u128::MAX.checked_shl(128 - len).unwrap_or(0)
}
