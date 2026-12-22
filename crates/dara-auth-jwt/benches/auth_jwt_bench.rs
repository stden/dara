#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::hint::black_box;

use axum::http::{header::AUTHORIZATION, HeaderMap, HeaderValue};
use criterion::{criterion_group, criterion_main, Criterion};
use dara_auth_jwt::{
    compute_telegram_hash, create_access_token_at, create_refresh_token, extract_bearer_token,
    now_unix_secs, validate_telegram_auth, verify_access_token, JwtConfig, JwtSecret,
    TelegramAuthData,
};

fn bench_auth_jwt(c: &mut Criterion) {
    let secret = JwtSecret::try_new("synthetic-benchmark-jwt-signing-secret-key-32b").unwrap();
    let cfg = JwtConfig::try_new(secret, "https://auth.example.test", "acme-api").unwrap();
    let now = now_unix_secs();
    let token = create_access_token_at(
        &cfg,
        "user-42",
        Some("ada@example.test".to_string()),
        Some("admin".to_string()),
        now,
    )
    .unwrap();

    c.bench_function("jwt_create_access_token", |b| {
        b.iter(|| {
            create_access_token_at(
                black_box(&cfg),
                black_box("user-42"),
                Some("ada@example.test".to_string()),
                Some("admin".to_string()),
                black_box(now),
            )
            .unwrap()
        })
    });

    c.bench_function("jwt_verify_access_token", |b| {
        b.iter(|| verify_access_token(black_box(&cfg), black_box(&token)).unwrap())
    });

    let mut headers = HeaderMap::new();
    headers.insert(
        AUTHORIZATION,
        HeaderValue::from_str(&format!("Bearer {token}")).unwrap(),
    );
    c.bench_function("extract_bearer_token", |b| {
        b.iter(|| extract_bearer_token(black_box(&headers)))
    });

    c.bench_function("create_refresh_token", |b| {
        b.iter(|| create_refresh_token().unwrap())
    });

    let bot_token = "123456789:synthetic-benchmark-bot-token";
    let mut tg = TelegramAuthData {
        id: 987_654_321,
        first_name: "Ada".to_string(),
        last_name: Some("Lovelace".to_string()),
        username: Some("ada_dev".to_string()),
        photo_url: Some("https://cdn.example.test/ada.png".to_string()),
        auth_date: 1_750_000_000,
        hash: String::new(),
    };
    tg.hash = compute_telegram_hash(&tg, bot_token);

    c.bench_function("telegram_validate_hmac", |b| {
        b.iter(|| {
            validate_telegram_auth(
                black_box(&tg),
                black_box(bot_token),
                black_box(1_750_000_060),
                300,
            )
            .unwrap()
        })
    });
}

criterion_group!(benches, bench_auth_jwt);
criterion_main!(benches);
