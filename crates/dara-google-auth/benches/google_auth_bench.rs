#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::hint::black_box;

use criterion::{criterion_group, criterion_main, Criterion};
use dara_google_auth::{AssertionKey, OAuthScope, ServiceAccountKey};

fn bench_google_auth(c: &mut Criterion) {
    let key = ServiceAccountKey::with_assertion_key(
        "bench-bot@acme-project.iam.gserviceaccount.com",
        "https://oauth2.googleapis.com/token",
        Some("key-01".to_string()),
        AssertionKey::Hs256Secret(b"synthetic-32-byte-google-auth-secret".to_vec()),
    );
    let scopes = vec![OAuthScope::webmasters_readonly(), OAuthScope::sheets()];

    c.bench_function("google_auth_build_jwt_assertion", |b| {
        b.iter(|| key.build_jwt_assertion(black_box(&scopes)).unwrap())
    });

    let raw_json = serde_json::json!({
        "type": "service_account",
        "client_email": "bench-bot@acme-project.iam.gserviceaccount.com",
        "private_key": "-----BEGIN PRIVATE KEY-----\nsynthetic\n-----END PRIVATE KEY-----\n",
        "private_key_id": "key-01",
        "token_uri": "https://oauth2.googleapis.com/token"
    })
    .to_string();

    c.bench_function("google_auth_parse_service_account_json", |b| {
        b.iter(|| ServiceAccountKey::from_json_str(black_box(&raw_json)).unwrap())
    });
}

criterion_group!(benches, bench_google_auth);
criterion_main!(benches);
