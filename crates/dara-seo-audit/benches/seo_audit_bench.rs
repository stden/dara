#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::hint::black_box;

use criterion::{criterion_group, criterion_main, Criterion};
use dara_seo_audit::{
    audit_ai_crawlers, extract_html_seo, parse_llms_txt, parse_robots_txt, parse_sitemap_xml,
};

const SAMPLE_HTML: &str = r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <title>Acme Platform — Cloud Security & Automation</title>
  <meta name="description" content="Deterministic cloud tooling and API platform for engineering teams.">
  <meta name="robots" content="index, follow">
  <link rel="canonical" href="https://acme.example.com/platform">
  <link rel="alternate" hreflang="en" href="https://acme.example.com/platform">
  <link rel="alternate" hreflang="et" href="https://acme.example.com/et/platvorm">
  <meta property="og:title" content="Acme Platform">
  <meta property="og:description" content="Deterministic cloud tooling.">
  <script type="application/ld+json">{"@context":"https://schema.org","@type":"Organization","name":"Acme"}</script>
</head>
<body>
  <h1>Acme Platform</h1>
  <h2>Capabilities</h2>
  <p>Zero-dependency Rust, Python, and Node tooling.</p>
</body>
</html>"#;

const SAMPLE_ROBOTS: &str = "\
User-agent: *
Allow: /
Disallow: /admin/
Disallow: /private/*.json$

User-agent: GPTBot
Allow: /docs/
Disallow: /internal/

User-agent: ClaudeBot
Allow: /

Sitemap: https://acme.example.com/sitemap.xml
";

const SAMPLE_LLMS: &str = "\
# Acme Platform

> Deterministic developer infrastructure.

## Docs

- [Quickstart](https://acme.example.com/docs/quickstart): Setup guide
- [API Reference](https://acme.example.com/docs/api): REST and MCP endpoints

## Policies

- [Security](https://acme.example.com/security): Disclosure policy
";

fn bench_seo_audit(c: &mut Criterion) {
    c.bench_function("seo_extract_html", |b| {
        b.iter(|| extract_html_seo(black_box(SAMPLE_HTML)))
    });

    c.bench_function("seo_parse_robots_txt", |b| {
        b.iter(|| parse_robots_txt(black_box(SAMPLE_ROBOTS)))
    });

    let ruleset = parse_robots_txt(SAMPLE_ROBOTS);
    c.bench_function("seo_audit_ai_crawlers", |b| {
        b.iter(|| audit_ai_crawlers(black_box(&ruleset), black_box("/docs/quickstart")))
    });

    let mut sitemap = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">"#,
    );
    for i in 0..100 {
        sitemap.push_str(&format!(
            "<url><loc>https://acme.example.com/articles/post-{i}</loc><lastmod>2026-12-01</lastmod></url>"
        ));
    }
    sitemap.push_str("</urlset>");

    c.bench_function("seo_parse_sitemap_xml_100_urls", |b| {
        b.iter(|| parse_sitemap_xml(black_box(&sitemap)))
    });

    c.bench_function("seo_parse_llms_txt", |b| {
        b.iter(|| parse_llms_txt(black_box(SAMPLE_LLMS)))
    });
}

criterion_group!(benches, bench_seo_audit);
criterion_main!(benches);
