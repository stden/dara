#![allow(clippy::unwrap_used, clippy::expect_used)]

use dara_seo_audit::{
    audit_ai_crawlers, evaluate_robots_path, extract_html_seo, parse_llms_txt, parse_robots_txt,
    parse_sitemap_xml, robots_pattern_matches,
};

#[test]
fn robots_parser_pattern_matcher_and_ai_crawler_audit() {
    let raw = r#"
# Global rules
invalid-line-without-colon
User-agent: *
Disallow: /admin/
Allow: /admin/public
Disallow: /*.pdf$
Unknown-directive: ignored

User-agent: GPTBot
Disallow: /

User-agent: ClaudeBot
Allow: /
Disallow:

Sitemap: https://example.test/sitemap.xml
"#;
    let rules = parse_robots_txt(raw);
    assert_eq!(rules.groups.len(), 3);
    assert_eq!(rules.sitemaps, vec!["https://example.test/sitemap.xml"]);

    assert!(evaluate_robots_path(&rules, "Googlebot", "/blog"));
    assert!(!evaluate_robots_path(&rules, "Googlebot", "/admin/secret"));
    assert!(evaluate_robots_path(
        &rules,
        "Googlebot",
        "/admin/public/info"
    ));
    assert!(!evaluate_robots_path(
        &rules,
        "Googlebot",
        "/docs/whitepaper.pdf"
    ));
    assert!(evaluate_robots_path(
        &rules,
        "Googlebot",
        "/docs/whitepaper.pdf?v=2"
    ));

    // Equal-length tie favors Allow
    let tie = parse_robots_txt("User-agent: *\nDisallow: /x\nAllow: /x\n");
    assert!(evaluate_robots_path(&tie, "AnyBot", "/x"));

    // Pattern edge cases
    assert!(robots_pattern_matches("/a*b*c$", "/a123b456c"));
    assert!(!robots_pattern_matches("/a*b", "/z/a/b"));
    assert!(!robots_pattern_matches("/a*missing", "/a/other"));
    assert!(robots_pattern_matches("/*$", "/anything"));
    assert!(robots_pattern_matches("/exact$", "/exact"));
    assert!(!robots_pattern_matches("/exact$", "/exact/more"));

    let ai = audit_ai_crawlers(&rules, "/blog");
    assert!(
        !ai.iter()
            .find(|s| s.user_agent == "GPTBot")
            .unwrap()
            .allowed
    );
    assert!(
        ai.iter()
            .find(|s| s.user_agent == "ClaudeBot")
            .unwrap()
            .allowed
    );
    assert!(
        ai.iter()
            .find(|s| s.user_agent == "PerplexityBot")
            .unwrap()
            .allowed
    );
}

#[test]
fn sitemap_parser_handles_urlset_index_duplicates_and_malformed_entries() {
    let urlset = r#"<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
  <url><loc>https://example.test/</loc><lastmod>2026-12-20</lastmod></url>
  <url><loc>https://example.test/</loc></url>
  <url><loc>http://example.test/legacy</loc></url>
  <url><loc>not-a-valid-url</loc></url>
  <url><lastmod>2026-12-20</lastmod></url>
  <url><loc>unclosed"#;

    let report = parse_sitemap_xml(urlset);
    assert!(!report.is_index);
    assert_eq!(report.entries.len(), 4);
    assert_eq!(report.duplicate_urls, vec!["https://example.test/"]);
    assert_eq!(report.non_https_urls, vec!["http://example.test/legacy"]);
    assert_eq!(report.invalid_urls, vec!["not-a-valid-url"]);

    let index = r#"<sitemapindex>
      <sitemap><loc>https://example.test/sitemap-blog.xml</loc></sitemap>
    </sitemapindex>"#;
    let idx_report = parse_sitemap_xml(index);
    assert!(idx_report.is_index);
    assert_eq!(idx_report.entries.len(), 1);
}

#[test]
fn llms_txt_parser_extracts_title_summary_and_sections() {
    let raw = r#"
# Acme Docs
> Practical engineering guides for Acme services.
- [Orphan](https://example.test/orphan)

## Guides
- [Quickstart](https://example.test/docs/start): Getting started in 5 minutes
- [Pricing](https://example.test/pricing)

## API
- [Reference](https://example.test/api): Full REST specification
"#;
    let doc = parse_llms_txt(raw);
    assert_eq!(doc.title.as_deref(), Some("Acme Docs"));
    assert_eq!(
        doc.summary.as_deref(),
        Some("Practical engineering guides for Acme services.")
    );
    assert_eq!(doc.sections.len(), 2);
    assert_eq!(doc.sections[0].heading, "Guides");
    assert_eq!(doc.sections[0].links.len(), 2);
    assert_eq!(
        doc.sections[0].links[0].description.as_deref(),
        Some("Getting started in 5 minutes")
    );
    assert!(doc.sections[0].links[1].description.is_none());
    assert_eq!(doc.sections[1].heading, "API");
}

#[test]
fn html_seo_extractor_parses_metadata_headings_images_links_and_json_ld() {
    let html = r#"<!doctype html>
<html lang="en">
<head>
  <title>Acme <span>Home</span></title>
  <meta name="description" content="Fast cloud tools" />
  <meta name="robots" content='index, follow' />
  <meta name="author" content="Acme" />
  <meta property="og:title" content="Acme OG" />
  <meta property="og:description" content="OG Desc" />
  <meta property="og:image" content="https://example.test/og.png" />
  <meta property="og:type" content="website" />
  <link rel="canonical" href="https://example.test/" />
  <script type="application/ld+json">{"@type":"WebSite"}</script>
  <script type="module"></script>
</head>
<body>
  <h1x>ignored</h1x>
  <h1>Main <b>Heading</b></h1>
  <img src="/a.png" alt="Logo" />
  <img src=/b.png />
  <a data-href="ignored" href="/pricing">Pricing</a>
  <a href=https://example.test/docs>Docs</a>
  <unclosed"#;

    let seo = extract_html_seo(html);
    assert_eq!(seo.lang.as_deref(), Some("en"));
    assert_eq!(seo.title.as_deref(), Some("Acme Home"));
    assert_eq!(seo.description.as_deref(), Some("Fast cloud tools"));
    assert_eq!(seo.robots_meta.as_deref(), Some("index, follow"));
    assert_eq!(seo.og_title.as_deref(), Some("Acme OG"));
    assert_eq!(seo.og_description.as_deref(), Some("OG Desc"));
    assert_eq!(seo.og_image.as_deref(), Some("https://example.test/og.png"));
    assert_eq!(seo.canonical.as_deref(), Some("https://example.test/"));
    assert_eq!(seo.h1s, vec!["Main Heading"]);
    assert_eq!(seo.json_ld_count, 1);
    assert_eq!(seo.images_total, 2);
    assert_eq!(seo.images_missing_alt, 1);
    assert_eq!(seo.links, vec!["/pricing", "https://example.test/docs"]);

    // Unclosed title/h1, malformed quotes/tags, ignored meta/link, empty href/h1 edge cases
    let truncated = extract_html_seo(
        r#"<meta charset="utf-8"><meta name="other" content="x"><link rel="icon" href="/fav.ico"><a href="">e</a><a href="unclosed><a href='unclosed><h1>   </h1><title>Broken<h1>Also broken<h1 class="open"#,
    );
    assert!(truncated.title.is_none());
    assert!(truncated.h1s.is_empty());
    assert!(truncated.canonical.is_none());
    assert!(truncated.links.is_empty());
    assert!(extract_html_seo(r#"<h1 class="open"#).h1s.is_empty());

    // Malformed llms.txt & empty doc edge cases
    let llms_edge =
        parse_llms_txt("# First\n# Second\n> One\n> Two\n## Sec\n- [no-url\n- [title](unclosed\n");
    assert_eq!(llms_edge.title.as_deref(), Some("First"));
    assert_eq!(llms_edge.summary.as_deref(), Some("One"));
    assert!(llms_edge.sections[0].links.is_empty());
    assert!(parse_llms_txt("").sections.is_empty());

    // Robots.txt edge cases: orphan directives, empty allow/disallow, empty doc, shorter rule after longer
    let r_edge = parse_robots_txt(
        "Allow: /orphan\nDisallow: /orphan\nUser-agent: *\nAllow:\nDisallow:\nDisallow: /blog/draft\nAllow: /blog\n",
    );
    assert!(!evaluate_robots_path(&r_edge, "AnyBot", "/blog/draft"));
    assert!(parse_robots_txt("").groups.is_empty());

    // Sitemap unclosed <loc> edge case
    let sm_edge =
        parse_sitemap_xml("<urlset><url><loc>https://example.test/no-close</url></urlset>");
    assert!(sm_edge.entries.is_empty());
}

#[test]
fn seo_audit_handles_case_insensitive_agents_and_large_sitemaps() {
    let rules = parse_robots_txt(
        "User-agent: *\nDisallow: /private/\n\nUser-agent: gptbot\nAllow: /private/docs\nDisallow: /private/\n",
    );
    assert!(evaluate_robots_path(
        &rules,
        "GPTBot",
        "/private/docs/guide"
    ));
    assert!(!evaluate_robots_path(&rules, "GPTBot", "/private/secret"));
    assert!(!evaluate_robots_path(
        &rules,
        "Googlebot",
        "/private/docs/guide"
    ));

    let mut xml = String::from(r#"<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">"#);
    for i in 0..200 {
        xml.push_str(&format!("<url><loc>https://example.test/p/{i}</loc></url>"));
    }
    xml.push_str("<url><loc>https://example.test/p/0</loc></url></urlset>");

    let report = parse_sitemap_xml(&xml);
    assert_eq!(report.entries.len(), 201);
    assert_eq!(report.duplicate_urls, vec!["https://example.test/p/0"]);
    assert!(report.non_https_urls.is_empty());
    assert!(report.invalid_urls.is_empty());
}
