#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::hint::black_box;

use criterion::{criterion_group, criterion_main, Criterion};
use dara_config::{
    bool_var_from, optional_var_from, port_from, required_var_from, u64_var_from, BindHost,
    HttpServerConfig, Port,
};

fn bench_config(c: &mut Criterion) {
    let lookup = |key: &str| {
        Ok(match key {
            "SERVER_ADDR" => Some("[::1]:8443".to_string()),
            "PORT" => Some("8080".to_string()),
            "ENABLE_METRICS" => Some("true".to_string()),
            "RATE_LIMIT_BURST" => Some("120".to_string()),
            "API_KEY" => Some("synthetic-config-key".to_string()),
            _ => None,
        })
    };

    c.bench_function("required_var_from", |b| {
        b.iter(|| required_var_from(black_box("API_KEY"), lookup).unwrap())
    });

    c.bench_function("optional_var_from", |b| {
        b.iter(|| optional_var_from(black_box("MISSING_KEY"), lookup))
    });

    c.bench_function("bool_var_from", |b| {
        b.iter(|| bool_var_from(black_box("ENABLE_METRICS"), false, lookup).unwrap())
    });

    c.bench_function("u64_var_from", |b| {
        b.iter(|| u64_var_from(black_box("RATE_LIMIT_BURST"), 60, lookup).unwrap())
    });

    c.bench_function("port_from", |b| {
        b.iter(|| port_from(black_box("PORT"), Port::DEFAULT.get(), lookup).unwrap())
    });

    c.bench_function("http_server_config_from_provider", |b| {
        b.iter(|| HttpServerConfig::from_provider(lookup).unwrap())
    });

    c.bench_function("bind_host_try_new_ipv6", |b| {
        b.iter(|| BindHost::try_new(black_box("[2001:db8::1]")).unwrap())
    });
}

criterion_group!(benches, bench_config);
criterion_main!(benches);
