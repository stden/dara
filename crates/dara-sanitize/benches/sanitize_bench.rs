#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::hint::black_box;

use criterion::{criterion_group, criterion_main, Criterion};
use dara_sanitize::{
    escape_html, escape_like_pattern, safe_json_ld, sniff_image_format, validate_https_url,
    validate_safe_href,
};
use serde_json::json;

fn bench_sanitize(c: &mut Criterion) {
    let html_payload =
        r#"<div class="card" data-x='1'>Hello & welcome <script>alert("xss")</script></div>"#;
    c.bench_function("sanitize_escape_html", |b| {
        b.iter(|| escape_html(black_box(html_payload)))
    });

    let ld = json!({
        "@context": "https://schema.org",
        "@type": "Organization",
        "name": "Acme & Co </script><script>alert(1)</script>",
        "url": "https://acme.example.com",
        "description": "Line\u{2028}separator\u{2029}safe"
    });
    c.bench_function("sanitize_safe_json_ld", |b| {
        b.iter(|| safe_json_ld(black_box(&ld)).unwrap())
    });

    c.bench_function("sanitize_validate_https_url", |b| {
        b.iter(|| validate_https_url(black_box("https://acme.example.com/docs/v2?q=rust")).unwrap())
    });

    c.bench_function("sanitize_validate_safe_href", |b| {
        b.iter(|| validate_safe_href(black_box("/pricing?plan=pro#faq")).unwrap())
    });

    c.bench_function("sanitize_escape_like_pattern", |b| {
        b.iter(|| escape_like_pattern(black_box(r"100%_fast\search_query%")))
    });

    let png_header = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00];
    c.bench_function("sanitize_sniff_image_format_png", |b| {
        b.iter(|| sniff_image_format(black_box(&png_header)))
    });
}

criterion_group!(benches, bench_sanitize);
criterion_main!(benches);
