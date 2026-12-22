#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::hint::black_box;

use criterion::{criterion_group, criterion_main, Criterion};
use dara_gsheets::{AssertionKey, OAuthScope, ServiceAccountKey, ValueRange};
use serde_json::json;

fn bench_gsheets(c: &mut Criterion) {
    let sa = ServiceAccountKey::with_assertion_key(
        "bench-bot@acme-project.iam.gserviceaccount.com",
        "https://oauth2.googleapis.com/token",
        Some("key-id-01".to_string()),
        AssertionKey::Hs256Secret(b"synthetic-32-byte-benchmark-secret!!".to_vec()),
    );
    let scopes = vec![OAuthScope::sheets(), OAuthScope::sheets_readonly()];

    c.bench_function("gsheets_build_jwt_assertion", |b| {
        b.iter(|| sa.build_jwt_assertion(black_box(&scopes)).unwrap())
    });

    let rows: Vec<Vec<serde_json::Value>> = (0..100)
        .map(|i| vec![json!(format!("row-{i}")), json!(i * 10), json!(true)])
        .collect();
    let range = ValueRange::rows("Sheet1!A1:C100", rows);
    let range_json = serde_json::to_string(&range).unwrap();

    c.bench_function("gsheets_value_range_serialize_100_rows", |b| {
        b.iter(|| serde_json::to_string(black_box(&range)).unwrap())
    });

    c.bench_function("gsheets_value_range_deserialize_100_rows", |b| {
        b.iter(|| serde_json::from_str::<ValueRange>(black_box(&range_json)).unwrap())
    });
}

criterion_group!(benches, bench_gsheets);
criterion_main!(benches);
