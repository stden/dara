#![allow(clippy::unwrap_used, clippy::expect_used)]

use dara_seo::{parse_page_with_limits, PageLimits, Url};

fn page() -> Url {
    Url::parse("https://example.com/").unwrap()
}

#[test]
fn default_limits_are_generous() {
    let limits = PageLimits::default();
    assert_eq!(limits.max_input_bytes, 4 * 1024 * 1024);
    assert_eq!(limits.max_list_len, 1_000);
    assert_eq!(limits.max_text_chars, 1_000);
}

#[test]
fn input_is_cut_on_a_char_boundary() {
    let limits = PageLimits {
        max_input_bytes: 9,
        ..PageLimits::default()
    };
    // The second "ż" occupies bytes 8..10, so the cut backs off to byte 8.
    let facts = parse_page_with_limits("<p>aa żż bb</p>", &page(), &limits);
    assert!(facts.truncated);
    assert_eq!(facts.word_count, 2);
}

#[test]
fn lists_and_maps_stop_at_max_list_len() {
    let limits = PageLimits {
        max_list_len: 1,
        ..PageLimits::default()
    };
    let html = r#"
        <link rel="canonical" href="/a"><link rel="canonical" href="/b">
        <link rel="alternate" hreflang="et" href="/et"><link rel="alternate" hreflang="ru" href="/ru">
        <meta property="og:title" content="Acme"><meta property="og:type" content="website">
        <meta name="twitter:card" content="summary"><meta name="twitter:site" content="@acme">
        <script type="application/ld+json">{"@type":"Thing"}</script>
        <script type="application/ld+json">{"@type":"Event"}</script>
        <h1>One</h1><h2>Two</h2>
        <a href="/one">One</a><a href="/two">Two</a>
        <img src="/1.png"><img src="/2.png">"#;
    let facts = parse_page_with_limits(html, &page(), &limits);
    assert!(facts.truncated);
    assert_eq!(facts.canonicals.len(), 1);
    assert_eq!(facts.hreflangs.len(), 1);
    assert_eq!(facts.open_graph.len(), 1);
    assert_eq!(facts.twitter.len(), 1);
    assert_eq!(facts.json_ld.blocks.len(), 1);
    assert_eq!(facts.json_ld.types, ["Thing"]);
    assert_eq!(facts.headings.len(), 1);
    assert_eq!(facts.links.len(), 1);
    assert_eq!(facts.images.len(), 1);
}

#[test]
fn duplicate_social_key_at_capacity_is_not_truncation() {
    let limits = PageLimits {
        max_list_len: 1,
        ..PageLimits::default()
    };
    let html =
        r#"<meta property="og:title" content="Acme"><meta property="og:title" content="Again">"#;
    let facts = parse_page_with_limits(html, &page(), &limits);
    assert!(!facts.truncated);
    assert_eq!(facts.open_graph["og:title"], "Acme");
}

#[test]
fn text_values_stop_at_max_text_chars() {
    let limits = PageLimits {
        max_text_chars: 3,
        ..PageLimits::default()
    };
    let facts = parse_page_with_limits("<title>Acme Widgets</title>", &page(), &limits);
    assert!(facts.truncated);
    assert_eq!(facts.title.as_deref(), Some("Acm"));

    let html = r#"<title>Acm</title>
        <meta name="description" content="Acm"><meta name="description" content="Ignored long text">
        <meta name="keywords" content="Unused long text">"#;
    let facts = parse_page_with_limits(html, &page(), &limits);
    assert!(!facts.truncated);
    assert_eq!(facts.meta_description.as_deref(), Some("Acm"));

    let html = r#"<meta property="og:title" content="Acme OG">"#;
    let facts = parse_page_with_limits(html, &page(), &limits);
    assert!(facts.truncated);
    assert_eq!(facts.open_graph["og:title"], "Acm");
}
