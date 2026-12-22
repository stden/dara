#![allow(clippy::unwrap_used, clippy::expect_used)]

use dara_seo::{parse_page, Heading, LinkScope, PageFacts, Url};

const ACME_PAGE: &str = r#"<!DOCTYPE html>
<html lang=" en-GB ">
<head>
<meta charset="UTF-8">
<title>  Acme   Widgets &amp; Tools </title>
<meta name="description" content="Acme sells   widgets.">
<meta name="description" content="Ignored second description">
<meta name="robots" content="index, follow">
<meta name="viewport" content="width=device-width">
<meta property="og:title" content="Acme OG">
<meta property="og:title" content="Ignored duplicate">
<meta property="og:image" content=" ">
<meta name="keywords" content="acme widgets">
<meta name="twitter:card" content="summary">
<meta property="article:author" content="Alice">
<meta name="generator">
<meta content="orphan content">
<link rel="canonical" href="/blog/post">
<link rel="alternate" hreflang="et" href="https://example.com/et/blog/post">
<link rel="alternate" hreflang="ru" href="/ru/blog/post">
<link rel="alternate" hreflang=" " href="/blank-lang">
<link rel="alternate" type="application/rss+xml" href="/feed.xml">
<link rel="icon" href="/favicon.ico">
<link rel="icon" href="/second.ico">
<link rel="stylesheet" href="/site.css">
<link rel="canonical">
<script type="application/ld+json">{"@context":"https://schema.org","@type":"Organization","name":"Acme"}</script>
<script type="application/ld+json; charset=utf-8"><!-- {"@context":"https://schema.org","@graph":[{"@type":"WebSite"},{"@type":["LocalBusiness","Organization"]}]} --></script>
<script type="application/ld+json">{ broken </script>
<script>var hidden = "script words";</script>
<script src="/app.js"></script>
<style>.x { color: red }</style>
</head>
<body>
<h1>Acme <em>Widgets</em></h1>
<p>Alice builds widgets for Acme.</p>
<h2>Pricing</h2>
<a href="/pricing" rel="Next NoFollow">See <b>pricing</b></a>
<a href="https://www.example.com/about">About</a>
<a href="https://example.org/partner">Partner</a>
<a href="mailto:alice@example.com">Mail</a>
<a name="anchor-without-href">x</a>
<img src="/img/a.png" alt="Widget">
<img src="b.png" alt="  ">
<img>
<svg><title>Icon title</title><text>svg words</text></svg>
<template><h3>Template heading</h3><a href="/t">t</a><img src="/t.png"></template>
<noscript>noscript words</noscript>
<h3>Contact</h3>
</body>
</html>"#;

fn url(raw: &str) -> Url {
    Url::parse(raw).unwrap()
}

fn acme_facts() -> PageFacts {
    parse_page(ACME_PAGE, &url("https://example.com/blog/post"))
}

fn heading(level: u8, text: &str) -> (u8, String) {
    (level, text.to_string())
}

fn heading_pairs(headings: &[Heading]) -> Vec<(u8, String)> {
    headings.iter().map(|h| (h.level, h.text.clone())).collect()
}

#[test]
fn extracts_head_metadata() {
    let facts = acme_facts();
    assert_eq!(facts.title.as_deref(), Some("Acme Widgets & Tools"));
    assert_eq!(
        facts.meta_description.as_deref(),
        Some("Acme sells widgets.")
    );
    assert_eq!(facts.meta_robots.as_deref(), Some("index, follow"));
    assert_eq!(facts.viewport.as_deref(), Some("width=device-width"));
    assert_eq!(facts.charset.as_deref(), Some("utf-8"));
    assert_eq!(facts.html_lang.as_deref(), Some("en-GB"));
    assert_eq!(
        facts.canonical(),
        Some(&url("https://example.com/blog/post"))
    );
    assert_eq!(facts.canonicals.len(), 1);
    assert_eq!(facts.favicon, Some(url("https://example.com/favicon.ico")));
    assert!(!facts.truncated);
}

#[test]
fn extracts_hreflang_alternates() {
    let facts = acme_facts();
    let pairs: Vec<(&str, &str)> = facts
        .hreflangs
        .iter()
        .map(|alt| (alt.lang.as_str(), alt.url.as_str()))
        .collect();
    assert_eq!(
        pairs,
        [
            ("et", "https://example.com/et/blog/post"),
            ("ru", "https://example.com/ru/blog/post"),
        ]
    );
}

#[test]
fn extracts_social_meta_first_value_wins() {
    let facts = acme_facts();
    assert_eq!(facts.open_graph.len(), 1);
    assert_eq!(facts.open_graph["og:title"], "Acme OG");
    assert_eq!(facts.twitter.len(), 1);
    assert_eq!(facts.twitter["twitter:card"], "summary");
}

#[test]
fn extracts_visible_headings_only() {
    let facts = acme_facts();
    assert_eq!(
        heading_pairs(&facts.headings),
        [
            heading(1, "Acme Widgets"),
            heading(2, "Pricing"),
            heading(3, "Contact")
        ]
    );
}

#[test]
fn classifies_links() {
    let facts = acme_facts();
    let summary: Vec<(&str, LinkScope, &str)> = facts
        .links
        .iter()
        .map(|link| (link.href.as_str(), link.scope, link.text.as_str()))
        .collect();
    assert_eq!(
        summary,
        [
            ("/pricing", LinkScope::Internal, "See pricing"),
            (
                "https://www.example.com/about",
                LinkScope::Internal,
                "About"
            ),
            (
                "https://example.org/partner",
                LinkScope::External,
                "Partner"
            ),
            ("mailto:alice@example.com", LinkScope::Other, "Mail"),
        ]
    );
    assert_eq!(facts.links[0].rel, ["next", "nofollow"]);
    assert!(facts.links[1].rel.is_empty());
    assert_eq!(facts.links[0].url, Some(url("https://example.com/pricing")));
}

#[test]
fn extracts_images_and_alt_presence() {
    let facts = acme_facts();
    let images: Vec<(Option<&str>, Option<&str>)> = facts
        .images
        .iter()
        .map(|img| (img.src.as_ref().map(Url::as_str), img.alt.as_deref()))
        .collect();
    assert_eq!(
        images,
        [
            (Some("https://example.com/img/a.png"), Some("Widget")),
            (Some("https://example.com/blog/b.png"), Some("")),
            (None, None),
        ]
    );
}

#[test]
fn collects_json_ld_blocks_and_graph_types() {
    let facts = acme_facts();
    assert_eq!(facts.json_ld.blocks.len(), 2);
    assert_eq!(facts.json_ld.invalid_blocks, 1);
    assert_eq!(
        facts.json_ld.types,
        ["Organization", "WebSite", "LocalBusiness"]
    );
}

#[test]
fn counts_visible_words_only() {
    // h1 (2) + paragraph (5) + h2 (1) + links (2 + 1 + 1 + 1) + bare anchor (1) + h3 (1).
    assert_eq!(acme_facts().word_count, 15);
}

#[test]
fn base_href_changes_resolution_but_not_scope() {
    let html = r#"<base target="_blank">
        <base href="https://cdn.example.org/assets/">
        <base href="https://ignored.example.net/">
        <img src="logo.png" alt="Acme"><a href="/home">Home</a>"#;
    let facts = parse_page(html, &url("https://example.com/"));
    assert_eq!(
        facts.images[0].src,
        Some(url("https://cdn.example.org/assets/logo.png"))
    );
    assert_eq!(
        facts.links[0].url,
        Some(url("https://cdn.example.org/home"))
    );
    assert_eq!(facts.links[0].scope, LinkScope::External);
}

#[test]
fn reads_charset_from_http_equiv() {
    let page = url("https://example.com/");
    let html = r#"<meta http-equiv="refresh" content="5">
        <meta http-equiv="Content-Type" content="text/html">
        <meta http-equiv="Content-Type" content="text/html; charset=&quot;Windows-1252&quot;; x=y">"#;
    assert_eq!(
        parse_page(html, &page).charset.as_deref(),
        Some("windows-1252")
    );
    let empty = r#"<meta http-equiv="content-type" content="text/html; charset=">"#;
    assert_eq!(parse_page(empty, &page).charset, None);
}

#[test]
fn closes_open_elements_at_end_of_input() {
    let page = url("https://example.com/");
    let facts = parse_page(r#"<h2>Dangling <a href="/x">link text"#, &page);
    assert_eq!(
        heading_pairs(&facts.headings),
        [heading(2, "Dangling link text")]
    );
    assert_eq!(facts.links[0].text, "link text");

    let facts = parse_page("<title>Unclosed title", &page);
    assert_eq!(facts.title.as_deref(), Some("Unclosed title"));

    let facts = parse_page(
        r#"<script type="Application/LD+JSON">{"@type":"Thing"}"#,
        &page,
    );
    assert_eq!(facts.json_ld.types, ["Thing"]);
}

#[test]
fn implicitly_closes_headings_and_links() {
    let page = url("https://example.com/");
    let html = r#"<h1>One<h2>Two</h2><a href="/a">A<a href="/b">B</a>"#;
    let facts = parse_page(html, &page);
    assert_eq!(
        heading_pairs(&facts.headings),
        [heading(1, "One"), heading(2, "Two")]
    );
    let texts: Vec<&str> = facts.links.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(texts, ["A", "B"]);
}

#[test]
fn skips_empty_and_svg_titles() {
    let page = url("https://example.com/");
    let html = "<svg><title>Icon</title></svg><title> </title><title>Second</title>";
    assert_eq!(parse_page(html, &page).title.as_deref(), Some("Second"));
}

#[test]
fn self_closing_svg_does_not_hide_text() {
    let page = url("https://example.com/");
    assert_eq!(
        parse_page("<p><svg/>visible words</p>", &page).word_count,
        2
    );
}

#[test]
fn ignores_scripts_without_json_ld_type() {
    let page = url("https://example.com/");
    let html = r#"<script>{"@type":"Thing"}</script><script type="text/javascript">{}</script>"#;
    let facts = parse_page(html, &page);
    assert!(facts.json_ld.blocks.is_empty());
    assert_eq!(facts.json_ld.invalid_blocks, 0);
}

#[test]
fn handles_hostless_page_urls_and_unresolvable_targets() {
    let page = url("file:///index.html");
    let html = r#"<a href="https://example.com/">Remote</a><a href="about.html">Local</a>
        <a href="http://exa mple.com/">Broken</a>
        <link rel="canonical" href="http://[::1">"#;
    let facts = parse_page(html, &page);
    let scopes: Vec<LinkScope> = facts.links.iter().map(|l| l.scope).collect();
    assert_eq!(
        scopes,
        [LinkScope::External, LinkScope::Other, LinkScope::Other]
    );
    assert_eq!(facts.links[2].url, None);
    assert!(facts.canonicals.is_empty());
}
