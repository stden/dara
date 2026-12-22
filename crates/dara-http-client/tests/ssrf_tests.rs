#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use dara_http_client::{
    build_ssrf_safe_client, is_non_global_ip, resolve_and_validate_url, validate_ip,
    validate_resolved_ips, validate_url, HttpClientConfig, SsrfError, SsrfPolicy,
};
use wiremock::{
    matchers::{method, path},
    Mock, MockServer, ResponseTemplate,
};

#[test]
fn non_global_ip_detection_covers_v4_and_v6_ranges() {
    let blocked: [IpAddr; 15] = [
        IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)),
        IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)),
        IpAddr::V4(Ipv4Addr::new(172, 16, 0, 1)),
        IpAddr::V4(Ipv4Addr::new(192, 168, 1, 1)),
        IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254)),
        IpAddr::V4(Ipv4Addr::new(100, 64, 0, 1)),
        IpAddr::V4(Ipv4Addr::new(198, 18, 0, 1)),
        IpAddr::V4(Ipv4Addr::new(240, 0, 0, 1)),
        IpAddr::V4(Ipv4Addr::new(0, 0, 0, 0)),
        IpAddr::V4(Ipv4Addr::new(224, 0, 0, 1)),
        IpAddr::V6(Ipv6Addr::LOCALHOST),
        IpAddr::V6(Ipv6Addr::UNSPECIFIED),
        IpAddr::V6("fd00::1".parse().unwrap()),
        IpAddr::V6("fe80::1".parse().unwrap()),
        IpAddr::V6("::ffff:127.0.0.1".parse().unwrap()),
    ];
    for ip in blocked {
        assert!(is_non_global_ip(ip), "expected {ip} to be non-global");
    }

    let allowed: [IpAddr; 3] = [
        IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34)),
        IpAddr::V6("2606:2800:220:1:248:1893:25c8:1946".parse().unwrap()),
        IpAddr::V6("::ffff:93.184.216.34".parse().unwrap()),
    ];
    for ip in allowed {
        assert!(!is_non_global_ip(ip), "expected {ip} to be global");
    }
}

#[test]
fn validate_url_enforces_scheme_credentials_host_and_ip_policies() {
    let default_policy = SsrfPolicy::default();
    assert!(validate_url("https://example.test/page", &default_policy).is_ok());
    assert!(validate_url("http://93.184.216.34/page", &default_policy).is_ok());
    assert!(validate_url(
        "https://[2606:2800:220:1:248:1893:25c8:1946]/",
        &default_policy
    )
    .is_ok());

    assert!(matches!(
        validate_url("not a url", &default_policy),
        Err(SsrfError::InvalidUrl(_))
    ));
    assert!(matches!(
        validate_url("ftp://example.test/file", &default_policy),
        Err(SsrfError::DisallowedScheme(s)) if s == "ftp"
    ));
    assert!(matches!(
        validate_url("https://user:pass@example.test/", &default_policy),
        Err(SsrfError::EmbeddedCredentials)
    ));
    assert!(matches!(
        validate_url("https://localhost/admin", &default_policy),
        Err(SsrfError::BlockedHost(_))
    ));
    assert!(matches!(
        validate_url("https://service.internal/metrics", &default_policy),
        Err(SsrfError::BlockedHost(_))
    ));
    assert!(matches!(
        validate_url("http://127.0.0.1:8080/", &default_policy),
        Err(SsrfError::BlockedIp(_))
    ));
    assert!(matches!(
        validate_url("http://[::1]:8080/", &default_policy),
        Err(SsrfError::BlockedIp(_))
    ));

    let strict = SsrfPolicy::strict_https();
    assert!(matches!(
        validate_url("http://example.test/", &strict),
        Err(SsrfError::DisallowedScheme(s)) if s == "http"
    ));
    assert!(validate_url("https://example.test/", &strict).is_ok());

    assert!(is_non_global_ip(IpAddr::V4(Ipv4Addr::new(198, 19, 0, 1))));
    assert!(is_non_global_ip(IpAddr::V6("2001:db8::1".parse().unwrap())));

    let loopback_ok = SsrfPolicy::default()
        .with_https_only(false)
        .with_allow_loopback(true)
        .with_max_redirects(2);
    assert!(validate_url("http://127.0.0.1:8080/", &loopback_ok).is_ok());
    assert!(validate_url("http://localhost:8080/", &loopback_ok).is_ok());
    assert!(validate_ip(IpAddr::V4(Ipv4Addr::LOCALHOST), &loopback_ok).is_ok());
    assert!(validate_ip(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)), &loopback_ok).is_err());
}

#[tokio::test]
async fn resolve_and_validate_checks_dns_and_resolved_ips() {
    let loopback_policy = SsrfPolicy::default().with_allow_loopback(true);
    let (url, ips) = resolve_and_validate_url("http://127.0.0.1:8080/health", &loopback_policy)
        .await
        .unwrap();
    assert_eq!(url.host_str(), Some("127.0.0.1"));
    assert_eq!(ips, vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]);

    let empty = validate_resolved_ips("empty.invalid", vec![], &loopback_policy);
    assert!(matches!(empty, Err(SsrfError::DnsResolution { .. })));

    let blocked_resolved = validate_resolved_ips(
        "loopback.test",
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
        &SsrfPolicy::default(),
    );
    assert!(matches!(blocked_resolved, Err(SsrfError::BlockedIp(_))));

    let bad_scheme = resolve_and_validate_url("ftp://example.test/", &SsrfPolicy::default()).await;
    assert!(matches!(bad_scheme, Err(SsrfError::DisallowedScheme(_))));

    let invalid_host = resolve_and_validate_url(
        "https://nonexistent.invalid.example/",
        &SsrfPolicy::default(),
    )
    .await;
    assert!(matches!(invalid_host, Err(SsrfError::DnsResolution { .. })));
}

#[tokio::test]
async fn ssrf_safe_client_validates_redirects_and_limits_hops() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/ok"))
        .respond_with(ResponseTemplate::new(200).set_body_string("safe"))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/redirect-ok"))
        .respond_with(
            ResponseTemplate::new(302).insert_header("location", format!("{}/ok", server.uri())),
        )
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/redirect-ssrf"))
        .respond_with(
            ResponseTemplate::new(302).insert_header("location", "http://169.254.169.254/latest"),
        )
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/redirect-loop"))
        .respond_with(
            ResponseTemplate::new(302)
                .insert_header("location", format!("{}/redirect-loop", server.uri())),
        )
        .mount(&server)
        .await;

    let policy = SsrfPolicy::default()
        .with_allow_loopback(true)
        .with_max_redirects(2);
    let client = build_ssrf_safe_client(&HttpClientConfig::new(), policy).unwrap();

    let ok_resp = client
        .get(format!("{}/redirect-ok", server.uri()))
        .send()
        .await
        .unwrap();
    assert_eq!(ok_resp.status(), 200);
    assert_eq!(ok_resp.text().await.unwrap(), "safe");

    let blocked = client
        .get(format!("{}/redirect-ssrf", server.uri()))
        .send()
        .await;
    assert!(blocked.is_err());

    let looped = client
        .get(format!("{}/redirect-loop", server.uri()))
        .send()
        .await;
    assert!(looped.is_err());
}

#[test]
fn ssrf_blocks_cloud_metadata_and_ipv4_mapped_ipv6_private_targets() {
    let policy = SsrfPolicy::default();
    for blocked_url in [
        "http://169.254.169.254/latest/meta-data/",
        "https://100.64.0.1/internal",
        "http://[::ffff:169.254.169.254]/latest/meta-data/",
        "http://[::ffff:10.0.0.1]/admin",
        "https://sub.localhost/secret",
        "https://localhost./secret",
        "https://api.local/secret",
    ] {
        assert!(
            validate_url(blocked_url, &policy).is_err(),
            "expected SSRF policy to reject {blocked_url}"
        );
    }
}
