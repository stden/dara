//! Address, hostname, and URL rules of `dara_http_client::safe` (no network access).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::net::{IpAddr, SocketAddr};

use dara_http_client::safe::{
    is_blocked_hostname, is_public_ip, resolve_public, validate_public_url, validate_url,
    AddressPolicy, SafeFetchError, UnsafeUrlError, MAX_URL_LEN,
};
use url::Url;

fn ip(raw: &str) -> IpAddr {
    raw.parse().unwrap()
}

#[test]
fn ipv4_special_purpose_ranges_are_not_public() {
    let blocked = [
        "0.0.0.0",
        "0.255.255.255",
        "10.0.0.1",
        "100.64.0.1",
        "100.127.255.254",
        "127.0.0.1",
        "127.255.255.254",
        "169.254.169.254",
        "172.16.0.1",
        "172.31.255.254",
        "192.0.0.1",
        "192.0.2.1",
        "192.88.99.1",
        "192.168.1.1",
        "198.18.0.1",
        "198.19.255.254",
        "198.51.100.1",
        "203.0.113.1",
        "224.0.0.1",
        "239.255.255.250",
        "240.0.0.1",
        "255.255.255.255",
    ];
    for raw in blocked {
        assert!(!is_public_ip(ip(raw)), "{raw} must not be public");
    }
}

#[test]
fn ipv4_addresses_just_outside_special_ranges_are_public() {
    let public = [
        "1.0.0.1",
        "9.255.255.254",
        "11.0.0.1",
        "100.63.255.254",
        "100.128.0.1",
        "126.255.255.254",
        "128.0.0.1",
        "169.253.0.1",
        "172.15.255.254",
        "172.32.0.1",
        "192.0.1.1",
        "192.0.3.1",
        "192.88.98.1",
        "192.167.0.1",
        "192.169.0.1",
        "198.17.255.254",
        "198.20.0.1",
        "198.51.99.1",
        "203.0.112.1",
        "223.255.255.254",
    ];
    for raw in public {
        assert!(is_public_ip(ip(raw)), "{raw} must be public");
    }
}

#[test]
fn ipv6_special_purpose_ranges_are_not_public() {
    let blocked = [
        "::",
        "::1",
        "::127.0.0.1",
        "::ffff:127.0.0.1",
        "::ffff:10.0.0.1",
        "::ffff:169.254.169.254",
        "64:ff9b::a00:1",
        "64:ff9b:1::1",
        "100::1",
        "2001::1",
        "2001:1ff:ffff::1",
        "2001:db8::1",
        "2002:7f00:1::1",
        "2002:a00:1::1",
        "3fff::1",
        "5f00::1",
        "fc00::1",
        "fd12:3456::1",
        "fe80::1",
        "fec0::1",
        "ff02::1",
    ];
    for raw in blocked {
        assert!(!is_public_ip(ip(raw)), "{raw} must not be public");
    }
}

#[test]
fn ipv6_global_unicast_and_embedded_public_ipv4_are_public() {
    let public = [
        "2001:200::1",
        "2001:db9::1",
        "2002:b00:1::1",
        "2a00::1",
        "3ffe:ffff::1",
        "::ffff:11.0.0.1",
        "::11.0.0.1",
        "64:ff9b::b00:1",
    ];
    for raw in public {
        assert!(is_public_ip(ip(raw)), "{raw} must be public");
    }
}

#[test]
fn local_internal_and_single_label_hostnames_are_blocked() {
    let blocked = [
        "",
        ".",
        "localhost",
        "LOCALHOST.",
        "api.localhost",
        "printer.local",
        "metadata.internal",
        "router.home.arpa",
        "1.0.0.127.in-addr.arpa",
        "arpa",
        "intranet",
        "127.0.0.1",
        "10.0.0.1",
        "[::1]",
        "::ffff:127.0.0.1",
    ];
    for host in blocked {
        assert!(is_blocked_hostname(host), "{host:?} must be blocked");
    }
}

#[test]
fn public_hostnames_and_public_ip_literals_are_not_blocked() {
    for host in [
        "example.com",
        "Example.COM.",
        "api.example.test",
        "local.example.org",
        "localhost.example.com",
        "11.0.0.1",
        "[2a00::1]",
    ] {
        assert!(!is_blocked_hostname(host), "{host:?} must be allowed");
    }
}

#[test]
fn validate_public_url_accepts_public_http_and_https_urls() {
    let url = validate_public_url("  https://example.com/path?q=1  ").unwrap();
    assert_eq!(url.as_str(), "https://example.com/path?q=1");
    assert!(validate_public_url("http://example.org:80/").is_ok());
    assert!(validate_public_url("https://example.org:443/").is_ok());
    assert!(validate_public_url("http://example.org:443/").is_ok());
    assert!(validate_public_url("http://11.0.0.1/").is_ok());
    assert!(validate_public_url("http://[2a00::1]/").is_ok());
}

#[test]
fn validate_public_url_rejects_unsafe_inputs() {
    let cases: [(&str, UnsafeUrlError); 12] = [
        (
            "",
            UnsafeUrlError::Parse(url::ParseError::RelativeUrlWithoutBase),
        ),
        (
            "example.com",
            UnsafeUrlError::Parse(url::ParseError::RelativeUrlWithoutBase),
        ),
        ("http://exa mple.com/", UnsafeUrlError::InvalidCharacters),
        (
            "http://example.com/\u{7}",
            UnsafeUrlError::InvalidCharacters,
        ),
        (
            "ftp://example.com/",
            UnsafeUrlError::Scheme("ftp".to_string()),
        ),
        (
            "mailto:alice@example.com",
            UnsafeUrlError::Scheme("mailto".to_string()),
        ),
        ("https://alice:pw@example.com/", UnsafeUrlError::Credentials),
        ("https://alice@example.com/", UnsafeUrlError::Credentials),
        ("https://example.com:8443/", UnsafeUrlError::Port(8443)),
        (
            "http://localhost/",
            UnsafeUrlError::BlockedHost("localhost".to_string()),
        ),
        (
            "http://127.0.0.1/",
            UnsafeUrlError::NonPublicAddress(ip("127.0.0.1")),
        ),
        (
            "http://[::ffff:7f00:1]/",
            UnsafeUrlError::NonPublicAddress(ip("::ffff:127.0.0.1")),
        ),
    ];
    for (raw, expected) in cases {
        assert_eq!(validate_public_url(raw), Err(expected), "{raw:?}");
    }
}

#[test]
fn validate_public_url_normalises_numeric_ipv4_hosts_before_checking() {
    for raw in ["http://2130706433/", "http://0x7f.1/", "http://0177.0.0.1/"] {
        assert_eq!(
            validate_public_url(raw),
            Err(UnsafeUrlError::NonPublicAddress(ip("127.0.0.1"))),
            "{raw}"
        );
    }
}

#[test]
fn validate_public_url_enforces_the_length_limit() {
    let long = format!("https://example.com/{}", "a".repeat(MAX_URL_LEN));
    assert_eq!(
        validate_public_url(&long),
        Err(UnsafeUrlError::TooLong {
            len: long.len(),
            max: MAX_URL_LEN,
        })
    );
}

#[test]
fn allow_loopback_admits_only_loopback_on_top_of_public_rules() {
    let policy = AddressPolicy::AllowLoopback;
    assert!(validate_url("http://127.0.0.1:8080/", policy).is_ok());
    assert!(validate_url("http://[::1]:8080/", policy).is_ok());
    assert!(validate_url("http://localhost:3000/", policy).is_ok());
    assert!(validate_url("http://api.localhost:3000/", policy).is_ok());
    assert!(validate_url("https://example.com:8443/", policy).is_ok());
    assert_eq!(
        validate_url("http://10.0.0.1/", policy),
        Err(UnsafeUrlError::NonPublicAddress(ip("10.0.0.1")))
    );
    assert_eq!(
        validate_url("http://printer.local/", policy),
        Err(UnsafeUrlError::BlockedHost("printer.local".to_string()))
    );
    assert_eq!(AddressPolicy::default(), AddressPolicy::PublicOnly);
}

#[test]
fn unsafe_url_errors_have_readable_messages() {
    assert_eq!(
        UnsafeUrlError::Port(8443).to_string(),
        "port 8443 is not allowed; use 80 or 443"
    );
    assert_eq!(
        UnsafeUrlError::NonPublicAddress(ip("10.0.0.1")).to_string(),
        "address 10.0.0.1 is not publicly routable"
    );
}

#[tokio::test]
async fn resolve_public_returns_ip_literals_without_dns() {
    let url = Url::parse("http://11.0.0.1:443/").unwrap();
    let addrs = resolve_public(&url, AddressPolicy::PublicOnly)
        .await
        .unwrap();
    assert_eq!(addrs, vec![SocketAddr::new(ip("11.0.0.1"), 443)]);
}

#[tokio::test]
async fn resolve_public_rejects_unsafe_urls_before_dns() {
    let url = Url::parse("http://localhost/").unwrap();
    let err = resolve_public(&url, AddressPolicy::PublicOnly)
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        SafeFetchError::Unsafe(UnsafeUrlError::BlockedHost(_))
    ));
}

#[tokio::test]
async fn resolve_public_resolves_localhost_only_when_loopback_is_allowed() {
    let url = Url::parse("http://localhost:3000/").unwrap();
    let addrs = resolve_public(&url, AddressPolicy::AllowLoopback)
        .await
        .unwrap();
    assert!(!addrs.is_empty());
    assert!(addrs
        .iter()
        .all(|addr| addr.ip().is_loopback() && addr.port() == 3000));
}
