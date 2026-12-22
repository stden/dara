#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::hint::black_box;

use criterion::{criterion_group, criterion_main, Criterion};
use dara_crypto::{ct_eq_str, escape_html, pkce, random_token, OpaqueToken, DEFAULT_TOKEN_BYTES};

fn bench_crypto(c: &mut Criterion) {
    c.bench_function("crypto_ct_eq_str", |b| {
        b.iter(|| {
            ct_eq_str(
                black_box("synthetic-bearer-token-value-1234"),
                black_box("synthetic-bearer-token-value-1234"),
            )
        })
    });

    c.bench_function("crypto_random_token_32b", |b| {
        b.iter(|| random_token(black_box(DEFAULT_TOKEN_BYTES)).unwrap())
    });

    let (plaintext, hash) = OpaqueToken::generate_with_prefix("dara_").unwrap();
    c.bench_function("crypto_opaque_token_verify", |b| {
        b.iter(|| hash.verify(black_box(&plaintext)))
    });

    let verifier = pkce::generate_verifier().unwrap();
    let challenge = pkce::s256_challenge(&verifier);
    c.bench_function("crypto_pkce_s256_verify", |b| {
        b.iter(|| pkce::verify(black_box(&verifier), black_box(&challenge)))
    });

    c.bench_function("crypto_escape_html", |b| {
        b.iter(|| escape_html(black_box(r#"<script>alert("xss") & '1'</script>"#)))
    });
}

criterion_group!(benches, bench_crypto);
criterion_main!(benches);
