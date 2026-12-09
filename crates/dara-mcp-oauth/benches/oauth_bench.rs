#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    hint::black_box,
    time::{Duration, Instant},
};

use criterion::{criterion_group, criterion_main, Criterion};
use dara_mcp_oauth::{
    compute_s256_challenge, hash_secret, verify_pkce_s256, WriteGuard, WriteGuardConfig,
};

fn bench_oauth(c: &mut Criterion) {
    let verifier = "dara-synthetic-pkce-verifier-with-43-plus-characters";
    let challenge = compute_s256_challenge(verifier);

    c.bench_function("pkce_s256_verify", |b| {
        b.iter(|| verify_pkce_s256(black_box(verifier), black_box(&challenge)))
    });
    c.bench_function("sha256_hash_secret", |b| {
        b.iter(|| hash_secret(black_box("synthetic-refresh-token-value")))
    });

    let mut guard = WriteGuard::new(WriteGuardConfig {
        max_operations: 100_000_000,
        window: Duration::from_secs(60),
        max_chars: 4000,
    });
    let now = Instant::now();
    c.bench_function("write_guard_check", |b| {
        b.iter(|| {
            guard
                .check_and_record(black_box("update draft"), true, now)
                .unwrap()
        })
    });
}

criterion_group!(benches, bench_oauth);
criterion_main!(benches);
