#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::hint::black_box;

use criterion::{criterion_group, criterion_main, Criterion};
use dara_oidc::{
    cookies::{pkce_s256_challenge, read_cookie},
    OidcUser, SessionManager, SubjectId,
};
use http::{header::COOKIE, HeaderMap, HeaderValue};

fn bench_oidc(c: &mut Criterion) {
    let mgr = SessionManager::try_new(b"synthetic-32-byte-oidc-bench-secret-key!!").unwrap();
    let user = OidcUser {
        sub: SubjectId::from("user-oidc-42"),
        email: "ada@example.test".to_string(),
        email_verified: true,
        name: Some("Ada Lovelace".to_string()),
        picture: Some("https://cdn.example.test/ada.png".to_string()),
    };
    let session = mgr.issue_session(&user, 3600).unwrap();

    c.bench_function("oidc_issue_session", |b| {
        b.iter(|| {
            mgr.issue_session(black_box(&user), black_box(3600))
                .unwrap()
        })
    });

    c.bench_function("oidc_verify_session", |b| {
        b.iter(|| mgr.verify_session(black_box(&session)).unwrap())
    });

    let verifier = "dara-oidc-synthetic-pkce-verifier-with-sufficient-entropy-43ch";
    c.bench_function("oidc_pkce_s256_challenge", |b| {
        b.iter(|| pkce_s256_challenge(black_box(verifier)))
    });

    let mut headers = HeaderMap::new();
    headers.insert(
        COOKIE,
        HeaderValue::from_str(&format!("theme=dark; dara_session={session}; locale=en-US"))
            .unwrap(),
    );
    c.bench_function("oidc_read_cookie", |b| {
        b.iter(|| read_cookie(black_box(&headers), black_box("dara_session")))
    });
}

criterion_group!(benches, bench_oidc);
criterion_main!(benches);
