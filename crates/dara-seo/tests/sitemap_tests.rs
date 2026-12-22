#![allow(clippy::unwrap_used, clippy::expect_used)]

use dara_seo::sitemap::{
    parse_sitemap, parse_sitemap_with_limits, SitemapError, SitemapKind, SitemapLimits,
};

const URLSET: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!-- generated for Acme -->
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9"
        xmlns:image="http://www.google.com/schemas/sitemap-image/1.1">
  <!DOCTYPE tag-soup-is-tolerated>
  <loc>https://example.com/stray</loc>
  </url>
  <url>
    <loc>
      https://example.com/?a=1&amp;b=2
    </loc>
    <lastmod> 2026-01-02 </lastmod>
    <changefreq>weekly</changefreq>
    <image:image><image:loc>https://example.com/img.png</image:loc></image:image>
  </url>
  <url><loc><![CDATA[https://example.com/cdata]]></loc><lastmod></lastmod></url>
  <url><lastmod>2026-01-01</lastmod></url>
  <url/>
  <url><loc><!-- not cdata --></loc></loc></url>
  <url><loc><![CDATA[https://example.com/unterminated></loc></url>
</urlset>"#;

fn entries(xml: &str) -> Vec<(String, Option<String>)> {
    parse_sitemap(xml)
        .unwrap()
        .entries
        .into_iter()
        .map(|entry| (entry.loc, entry.lastmod))
        .collect()
}

#[test]
fn parses_urlset_entries() {
    let sitemap = parse_sitemap(URLSET).unwrap();
    assert_eq!(sitemap.kind, SitemapKind::UrlSet);
    assert!(!sitemap.truncated);
    assert_eq!(
        entries(URLSET),
        [
            (
                "https://example.com/?a=1&b=2".to_string(),
                Some("2026-01-02".to_string())
            ),
            ("https://example.com/cdata".to_string(), None),
        ]
    );
}

#[test]
fn parses_prefixed_sitemap_index() {
    let xml = r#"<sm:sitemapindex xmlns:sm="http://www.sitemaps.org/schemas/sitemap/0.9">
        <sm:sitemap><sm:loc>https://example.com/a.xml</sm:loc>
            <sm:lastmod>2026-02-03T04:05:06+00:00</sm:lastmod></sm:sitemap>
        <sitemap><loc>https://example.com/other-namespace.xml</loc></sitemap>
    </sm:sitemapindex>"#;
    let sitemap = parse_sitemap(xml).unwrap();
    assert_eq!(sitemap.kind, SitemapKind::Index);
    assert_eq!(
        entries(xml),
        [(
            "https://example.com/a.xml".to_string(),
            Some("2026-02-03T04:05:06+00:00".to_string())
        )]
    );
}

#[test]
fn rejects_documents_without_a_sitemap_root() {
    let html =
        "<!DOCTYPE html><html><body><url><loc>https://example.com/</loc></url></body></html>";
    assert_eq!(parse_sitemap(html), Err(SitemapError::NotASitemap));
    assert_eq!(parse_sitemap(""), Err(SitemapError::NotASitemap));
    assert_eq!(parse_sitemap("plain text"), Err(SitemapError::NotASitemap));
    assert_eq!(
        SitemapError::NotASitemap.to_string(),
        "document root is neither <urlset> nor <sitemapindex>"
    );
}

#[test]
fn stops_at_max_entries() {
    let limits = SitemapLimits {
        max_entries: 1,
        ..SitemapLimits::default()
    };
    let xml = "<urlset><url><loc>https://example.com/1</loc></url>\
               <url><loc>https://example.com/2</loc></url></urlset>";
    let sitemap = parse_sitemap_with_limits(xml, &limits).unwrap();
    assert!(sitemap.truncated);
    assert_eq!(sitemap.entries.len(), 1);
}

#[test]
fn stops_at_max_input_bytes() {
    let xml = "<urlset><url><loc>https://example.com/1</loc></url>\
               <url><loc>https://example.com/2</loc></url></urlset>";
    let limits = SitemapLimits {
        max_input_bytes: xml.find("<url><loc>https://example.com/2").unwrap(),
        ..SitemapLimits::default()
    };
    let sitemap = parse_sitemap_with_limits(xml, &limits).unwrap();
    assert!(sitemap.truncated);
    assert_eq!(sitemap.entries.len(), 1);
}

#[test]
fn default_limits_follow_the_protocol() {
    let limits = SitemapLimits::default();
    assert_eq!(limits.max_input_bytes, 50 * 1024 * 1024);
    assert_eq!(limits.max_entries, 50_000);
}
