#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    hint::black_box,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    time::{Duration, Instant},
};

use criterion::{criterion_group, criterion_main, Criterion};
use dara_rate_limit::{extract_client_ip, KeyedRateLimiter, ProxyTrust, RateLimitConfig};
use http::{HeaderMap, HeaderValue};

fn bench_rate_limit(c: &mut Criterion) {
    let cfg = RateLimitConfig::try_new(100_000, Duration::from_secs(60))
        .unwrap()
        .with_max_tracked_keys(10_000)
        .unwrap();
    let limiter = KeyedRateLimiter::new(cfg);
    let now = Instant::now();

    c.bench_function("gcra_check_single_hot_key", |b| {
        b.iter(|| limiter.check_at(black_box("203.0.113.10"), black_box(now)))
    });

    let keys: Vec<String> = (0..256).map(|i| format!("203.0.113.{i}")).collect();
    let mut idx = 0usize;
    c.bench_function("gcra_check_rotating_256_keys", |b| {
        b.iter(|| {
            let key = &keys[idx & 255];
            idx = idx.wrapping_add(1);
            limiter.check_at(black_box(key), black_box(now))
        })
    });

    let trust = ProxyTrust::Explicit(vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]);
    let peer = Some(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 44321));
    let mut headers = HeaderMap::new();
    headers.insert(
        "x-forwarded-for",
        HeaderValue::from_static("198.51.100.77, 10.0.0.1"),
    );

    c.bench_function("extract_client_ip_trusted_xff", |b| {
        b.iter(|| extract_client_ip(black_box(peer), black_box(&headers), black_box(&trust)))
    });
}

criterion_group!(benches, bench_rate_limit);
criterion_main!(benches);
