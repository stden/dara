#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::hint::black_box;

use criterion::{criterion_group, criterion_main, Criterion};
use dara_notify::{escape_html, hmac_sha256_hex, split_chunks, Notification};

fn bench_notify(c: &mut Criterion) {
    let raw_html =
        "<script>alert('xss')</script> Deploy <b>v2.4.1</b> & verify \"health\" checks > 99.9%";
    c.bench_function("notify_escape_html", |b| {
        b.iter(|| escape_html(black_box(raw_html)))
    });

    let long_utf8 = "Обновление сервиса завершено успешно — статус OK ✅\n".repeat(120);
    c.bench_function("notify_split_chunks_utf8", |b| {
        b.iter(|| split_chunks(black_box(&long_utf8), black_box(512)))
    });

    let key = b"synthetic-webhook-signing-secret-32b";
    let body = br#"{"subject":"Alert","body":"High latency on edge-01","severity":"warning"}"#;
    c.bench_function("notify_hmac_sha256_hex", |b| {
        b.iter(|| hmac_sha256_hex(black_box(key), black_box(body)))
    });

    let note = Notification::new("Deploy completed", "Release 1.9.0 rolled out cleanly.")
        .with_meta("service", "acme-api")
        .with_meta("region", "eu-north-1");
    c.bench_function("notify_serialize_notification", |b| {
        b.iter(|| serde_json::to_string(black_box(&note)).unwrap())
    });
}

criterion_group!(benches, bench_notify);
criterion_main!(benches);
