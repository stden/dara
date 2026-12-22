#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::Duration,
};

use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{HeaderMap, HeaderValue, Request, StatusCode},
    middleware,
    routing::get,
    Router,
};
use dara_rate_limit::{
    extract_client_ip, rate_limit_middleware, ClientIp, ClientIpPolicy, ForwardedHeader, IpNetwork,
    IpRateLimiter, ProxyTrust, RateLimitConfig, RateLimitState,
};
use tower::ServiceExt;

fn ip(raw: &str) -> IpAddr {
    raw.parse().unwrap()
}

fn peer(raw: &str) -> Option<SocketAddr> {
    Some(raw.parse().unwrap())
}

fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
    let mut map = HeaderMap::new();
    for (name, value) in pairs {
        map.append(*name, HeaderValue::from_static(value));
    }
    map
}

fn net(raw: &str) -> IpNetwork {
    raw.parse().unwrap()
}

#[test]
fn ip_network_parses_masks_formats_and_matches() {
    let v4 = net(" 10.1.2.3/8 ");
    assert_eq!(v4.network(), ip("10.0.0.0"));
    assert_eq!(v4.prefix_len(), 8);
    assert_eq!(v4.to_string(), "10.0.0.0/8");
    assert!(v4.contains(ip("10.255.0.1")));
    assert!(v4.contains(ip("::ffff:10.9.9.9")));
    assert!(!v4.contains(ip("11.0.0.1")));
    assert!(!v4.contains(ip("2001:db8::1")));

    let host = net("192.0.2.7");
    assert_eq!(host.prefix_len(), 32);
    assert!(host.contains(ip("192.0.2.7")));
    assert!(!host.contains(ip("192.0.2.8")));
    assert_eq!(IpNetwork::from(ip("192.0.2.7")), host);

    let everything = net("0.0.0.0/0");
    assert!(everything.contains(ip("203.0.113.1")));
    assert!(!everything.contains(ip("::1")));

    let v6 = net("2001:db8:abcd::1/48");
    assert_eq!(v6.to_string(), "2001:db8:abcd::/48");
    assert!(v6.contains(ip("2001:db8:abcd:ffff::9")));
    assert!(!v6.contains(ip("2001:db8:abce::1")));
    assert!(!v6.contains(ip("10.0.0.1")));
    assert_eq!(net("::/0").prefix_len(), 0);
    assert_eq!(net("2001:db8::1").prefix_len(), 128);
    assert_eq!(net("::ffff:198.51.100.0/24").network(), ip("198.51.100.0"));

    assert!("not-an-ip/8".parse::<IpNetwork>().is_err());
    assert!("10.0.0.0/abc".parse::<IpNetwork>().is_err());
    assert!("10.0.0.0/33".parse::<IpNetwork>().is_err());
    assert!("2001:db8::/129".parse::<IpNetwork>().is_err());
    assert!(IpNetwork::try_new(ip("10.0.0.0"), 40).is_err());
}

#[test]
fn networks_trust_accepts_cidr_peers_and_skips_trusted_hops() {
    let trust = ProxyTrust::Networks(vec![net("172.16.0.0/24"), net("::1")]);
    assert!(trust.is_trusted_peer(ip("172.16.0.9")));
    assert!(trust.is_trusted_peer(ip("::1")));
    assert!(!trust.is_trusted_peer(ip("172.16.1.9")));

    let proxy = peer("172.16.0.2:8080");
    let chain = headers(&[("x-forwarded-for", "203.0.113.5, 172.16.0.10")]);
    assert_eq!(
        extract_client_ip(proxy, &chain, &trust),
        Some(ClientIp::new(ip("203.0.113.5")))
    );

    // Every hop is a trusted proxy: the furthest (leftmost) hop is the client.
    let internal = headers(&[("x-forwarded-for", "172.16.0.10, 172.16.0.11")]);
    assert_eq!(
        extract_client_ip(proxy, &internal, &trust),
        Some(ClientIp::new(ip("172.16.0.10")))
    );

    // An untrusted peer never gets its forwarded headers honoured.
    assert_eq!(
        extract_client_ip(peer("198.51.100.1:1"), &chain, &trust),
        Some(ClientIp::new(ip("198.51.100.1")))
    );
}

#[test]
fn forwarded_for_chains_follow_field_order_and_reject_garbage() {
    let trust = ProxyTrust::LoopbackOnly;
    let proxy = peer("127.0.0.1:9000");

    // Loopback hops appended by a second local proxy are skipped.
    let local_chain = headers(&[("x-forwarded-for", "198.51.100.1, 127.0.0.1")]);
    assert_eq!(
        extract_client_ip(proxy, &local_chain, &trust),
        Some(ClientIp::new(ip("198.51.100.1")))
    );

    // Repeated field lines are one comma-separated list; the last line is the newest.
    let split = headers(&[
        ("x-forwarded-for", "192.0.2.66"),
        ("x-forwarded-for", "198.51.100.2"),
    ]);
    assert_eq!(
        extract_client_ip(proxy, &split, &trust),
        Some(ClientIp::new(ip("198.51.100.2")))
    );

    // Garbage spoofed on the left is never reached.
    let spoofed = headers(&[("x-forwarded-for", "bad-ip, 203.0.113.5")]);
    assert_eq!(
        extract_client_ip(proxy, &spoofed, &trust),
        Some(ClientIp::new(ip("203.0.113.5")))
    );

    // Garbage behind trusted hops makes the chain unusable: fall back to the peer.
    let broken = headers(&[("x-forwarded-for", "bad-ip, 127.0.0.1")]);
    assert_eq!(
        extract_client_ip(proxy, &broken, &trust),
        Some(ClientIp::new(ip("127.0.0.1")))
    );

    let mut non_utf8 = HeaderMap::new();
    non_utf8.insert(
        "x-forwarded-for",
        HeaderValue::from_bytes(b"\xff\xfe").unwrap(),
    );
    assert_eq!(
        extract_client_ip(proxy, &non_utf8, &trust),
        Some(ClientIp::new(ip("127.0.0.1")))
    );

    // `ForwardedHeadersOnly` trusts no individual hop: the newest entry wins.
    assert_eq!(
        extract_client_ip(None, &local_chain, &ProxyTrust::ForwardedHeadersOnly),
        Some(ClientIp::new(ip("127.0.0.1")))
    );
}

#[test]
fn single_value_headers_ignore_ambiguous_duplicates() {
    let trust = ProxyTrust::LoopbackOnly;
    let proxy = peer("127.0.0.1:9000");

    let duplicated = headers(&[
        ("x-real-ip", "198.51.100.7"),
        ("x-real-ip", "198.51.100.8"),
        ("x-forwarded-for", "203.0.113.9"),
    ]);
    assert_eq!(
        extract_client_ip(proxy, &duplicated, &trust),
        Some(ClientIp::new(ip("203.0.113.9")))
    );

    let mut non_utf8 = HeaderMap::new();
    non_utf8.insert("x-real-ip", HeaderValue::from_bytes(b"\xff").unwrap());
    assert_eq!(
        extract_client_ip(proxy, &non_utf8, &trust),
        Some(ClientIp::new(ip("127.0.0.1")))
    );
}

#[test]
fn client_ip_policy_selects_headers_in_order() {
    let cloudflare_edge = net("198.51.100.0/24");
    let policy = ClientIpPolicy::new(ProxyTrust::Networks(vec![cloudflare_edge])).with_headers([
        ForwardedHeader::CfConnectingIp,
        ForwardedHeader::XForwardedFor,
    ]);
    assert_eq!(
        policy.headers(),
        &[
            ForwardedHeader::CfConnectingIp,
            ForwardedHeader::XForwardedFor
        ]
    );
    assert_eq!(policy.trust(), &ProxyTrust::Networks(vec![cloudflare_edge]));

    let edge = peer("198.51.100.20:443");
    let all = headers(&[
        ("x-real-ip", "192.0.2.1"),
        ("cf-connecting-ip", "203.0.113.50"),
        ("x-forwarded-for", "192.0.2.2"),
    ]);
    assert_eq!(
        policy.extract(edge, &all),
        Some(ClientIp::new(ip("203.0.113.50")))
    );

    // X-Real-IP is not in the policy, so only X-Forwarded-For remains.
    let no_cf = headers(&[("x-real-ip", "192.0.2.1"), ("x-forwarded-for", "192.0.2.2")]);
    assert_eq!(
        policy.extract(edge, &no_cf),
        Some(ClientIp::new(ip("192.0.2.2")))
    );

    let default_policy = ClientIpPolicy::from(ProxyTrust::LoopbackOnly);
    assert_eq!(
        default_policy.headers(),
        &[ForwardedHeader::XRealIp, ForwardedHeader::XForwardedFor]
    );
    assert_eq!(
        default_policy.extract(peer("127.0.0.1:1"), &all),
        Some(ClientIp::new(ip("192.0.2.1")))
    );

    let peer_only = ClientIpPolicy::new(ProxyTrust::LoopbackOnly).with_headers([]);
    assert_eq!(
        peer_only.extract(peer("127.0.0.1:1"), &all),
        Some(ClientIp::new(ip("127.0.0.1")))
    );
    assert_eq!(peer_only.extract(None, &all), None);

    let headers_only = ClientIpPolicy::new(ProxyTrust::ForwardedHeadersOnly);
    assert_eq!(
        headers_only.extract(None, &all),
        Some(ClientIp::new(ip("192.0.2.1")))
    );

    for (header, name) in [
        (ForwardedHeader::XRealIp, "x-real-ip"),
        (ForwardedHeader::CfConnectingIp, "cf-connecting-ip"),
        (ForwardedHeader::XForwardedFor, "x-forwarded-for"),
    ] {
        assert_eq!(header.header_name(), name);
    }
}

#[tokio::test]
async fn middleware_uses_configured_client_ip_policy() {
    let cfg = RateLimitConfig::try_new(1, Duration::from_secs(60)).unwrap();
    let policy = ClientIpPolicy::new(ProxyTrust::LoopbackOnly)
        .with_headers([ForwardedHeader::CfConnectingIp]);
    let state = RateLimitState::new(Arc::new(IpRateLimiter::new(cfg)), ProxyTrust::None)
        .with_client_ip_policy(policy);
    let app = Router::new()
        .route("/", get(|| async { "ok" }))
        .layer(middleware::from_fn_with_state(state, rate_limit_middleware));

    let request = |client: &'static str| {
        let mut req = Request::builder()
            .uri("/")
            .header("cf-connecting-ip", client)
            .body(Body::empty())
            .unwrap();
        req.extensions_mut()
            .insert(ConnectInfo::<SocketAddr>("127.0.0.1:5000".parse().unwrap()));
        req
    };

    let first = app.clone().oneshot(request("203.0.113.1")).await.unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    let other_client = app.clone().oneshot(request("203.0.113.2")).await.unwrap();
    assert_eq!(other_client.status(), StatusCode::OK);
    let repeat = app.oneshot(request("203.0.113.1")).await.unwrap();
    assert_eq!(repeat.status(), StatusCode::TOO_MANY_REQUESTS);
}
