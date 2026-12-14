#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::hint::black_box;

use criterion::{criterion_group, criterion_main, Criterion};
use dara_service::{constant_time_eq_str, ApiError, BearerToken};

fn bench_service(c: &mut Criterion) {
    let token = BearerToken::new("alice", "synthetic-bearer-token-value-1234").unwrap();
    c.bench_function("constant_time_eq_str", |b| {
        b.iter(|| {
            constant_time_eq_str(
                black_box("synthetic-bearer-token-value-1234"),
                black_box("synthetic-bearer-token-value-1234"),
            )
        })
    });
    c.bench_function("bearer_token_matches", |b| {
        b.iter(|| token.matches(black_box("synthetic-bearer-token-value-1234")))
    });
    c.bench_function("api_error_problem_details", |b| {
        b.iter(|| ApiError::unauthorized(black_box("missing credential")).to_problem())
    });
}

criterion_group!(benches, bench_service);
criterion_main!(benches);
