#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fmt::Write;
use std::hint::black_box;

use criterion::{criterion_group, criterion_main, Criterion};
use dara_seo::{parse_page, robots::RobotsTxt, sitemap::parse_sitemap, Url};

fn synthetic_page(sections: usize) -> String {
    let mut html = String::from(
        r#"<!DOCTYPE html><html lang="en"><head><title>Acme Widgets</title>
        <meta name="description" content="Acme sells widgets.">
        <link rel="canonical" href="https://example.com/">
        <script type="application/ld+json">{"@context":"https://schema.org","@graph":[{"@type":"Organization","name":"Acme"},{"@type":"WebSite"}]}</script>
        </head><body>"#,
    );
    for i in 0..sections {
        write!(
            html,
            r#"<h2>Section {i}</h2><p>Alice builds widget {i} for Acme with care.</p>
            <a href="/widgets/{i}">Widget {i}</a><img src="/img/{i}.png" alt="Widget {i}">"#
        )
        .unwrap();
    }
    html.push_str("</body></html>");
    html
}

fn synthetic_sitemap(urls: usize) -> String {
    let mut xml = String::from(r#"<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">"#);
    for i in 0..urls {
        write!(
            xml,
            "<url><loc>https://example.com/p/{i}</loc><lastmod>2026-01-01</lastmod></url>"
        )
        .unwrap();
    }
    xml.push_str("</urlset>");
    xml
}

fn bench_seo(c: &mut Criterion) {
    let base = Url::parse("https://example.com/").unwrap();
    let page = synthetic_page(200);
    c.bench_function("parse_page_200_sections", |b| {
        b.iter(|| parse_page(black_box(&page), black_box(&base)))
    });

    let robots = RobotsTxt::parse(
        "User-agent: *\nDisallow: /private/\nAllow: /private/public\nDisallow: /*.pdf$\n\
         User-agent: GPTBot\nDisallow: /\n",
    );
    c.bench_function("robots_decide", |b| {
        b.iter(|| robots.is_allowed(black_box("ExampleBot"), black_box("/private/public/a.html")))
    });

    let sitemap = synthetic_sitemap(1_000);
    c.bench_function("parse_sitemap_1000_urls", |b| {
        b.iter(|| parse_sitemap(black_box(&sitemap)).unwrap())
    });
}

criterion_group!(benches, bench_seo);
criterion_main!(benches);
