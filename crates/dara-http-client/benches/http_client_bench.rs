#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    hint::black_box,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    time::Duration,
};

use criterion::{criterion_group, criterion_main, Criterion};
use dara_http_client::{
    inject_correlation_headers, is_non_global_ip, parse_retry_after, validate_ip, validate_url,
    RetryPolicy, SsrfPolicy,
};
use http::{header::RETRY_AFTER, HeaderMap, HeaderValue};

fn bench_http_client(c: &mut Criterion) {
    let policy = SsrfPolicy::default();
    let public_ip = IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34));
    let metadata_ip = IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254));
    let mapped_v6 = IpAddr::V6(Ipv6Addr::new(0, 0, 0, 0, 0, 0xffff, 0x7f00, 0x0001));

    c.bench_function("ssrf_validate_url_https", |b| {
        b.iter(|| {
            validate_url(
                black_box("https://api.example.com/v1/items?page=2"),
                black_box(&policy),
            )
            .unwrap()
        })
    });

    c.bench_function("ssrf_validate_ip_public", |b| {
        b.iter(|| validate_ip(black_box(public_ip), black_box(&policy)).unwrap())
    });

    c.bench_function("ssrf_is_non_global_ip_checks", |b| {
        b.iter(|| {
            (
                is_non_global_ip(black_box(public_ip)),
                is_non_global_ip(black_box(metadata_ip)),
                is_non_global_ip(black_box(mapped_v6)),
            )
        })
    });

    let retry = RetryPolicy::default()
        .with_max_retries(4)
        .with_base_delay(Duration::from_millis(50))
        .with_max_delay(Duration::from_secs(5));
    c.bench_function("retry_policy_delay_for_attempt", |b| {
        b.iter(|| retry.delay_for_attempt(black_box(3), black_box(None)))
    });

    let mut headers = HeaderMap::new();
    headers.insert(RETRY_AFTER, HeaderValue::from_static("120"));
    c.bench_function("parse_retry_after_delta_seconds", |b| {
        b.iter(|| parse_retry_after(black_box(&headers)))
    });

    c.bench_function("inject_correlation_headers", |b| {
        b.iter(|| {
            let mut hdrs = HeaderMap::new();
            inject_correlation_headers(
                &mut hdrs,
                black_box(Some("req-0192837465")),
                black_box(Some(
                    "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01",
                )),
            )
            .unwrap();
            hdrs
        })
    });
}

criterion_group!(benches, bench_http_client);
criterion_main!(benches);
