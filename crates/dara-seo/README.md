# dara-seo

Pure, offline SEO and GEO parsing primitives. The crate turns documents a crawler has already fetched into plain facts; it performs no network I/O and contains no audit rules or messages.

## Features

- **Page facts** (`parse_page`): title, meta description, meta robots, viewport, charset, `<html lang>`, canonicals, `hreflang` alternates, favicon, `<h1>`..`<h6>` headings with text, links (resolved URL, `rel`, internal/external/other, anchor text), images (`src`, `alt` presence), JSON-LD blocks with `@graph`-aware `@type` flattening, Open Graph and Twitter card meta, and visible word count. `PageLimits` bounds input size, list lengths and text lengths.
- **JSON-LD** (`json_ld`): block parsing (tolerating `<!-- -->` wrappers), node flattening across arrays and `@graph`, and distinct `@type` collection.
- **robots.txt** (`robots`): RFC 9309 groups with case-insensitive product-token selection and merging, `*` fallback, longest-match precedence with `Allow` winning ties, `*` / `$` wildcards, percent-encoding normalisation, implicit `/robots.txt` allow, `Sitemap` lines and `Crawl-delay`.
- **Sitemaps** (`sitemap`): `urlset` and `sitemapindex` with `loc` and `lastmod`, namespace prefixes, entities, `CDATA`, size and entry limits, and rejection of HTML fallbacks.
- **llms.txt** (`llms_txt`): title, summary blockquote, `##` sections, and `- [title](url): notes` links.
- **Crawler registry** (`bots`): `KnownBot { token, operator, category }` for crawlers whose `robots.txt` tokens are documented by their operators, grouped as `Search`, `AiTraining`, `AiSearch`, `AiUserFetch` and `Social`.

HTML and sitemap XML are tokenized with [`html5gum`](https://crates.io/crates/html5gum), a dependency-free, `#![forbid(unsafe_code)]`, WHATWG-compliant tokenizer.

## Example

```rust
use dara_seo::{
    bots::{bots_in, BotCategory},
    parse_page,
    robots::RobotsTxt,
    sitemap::parse_sitemap,
    LinkScope, Url,
};

let page_url = Url::parse("https://example.com/widgets")?;
let html = r#"<html lang="en"><head>
    <title>Acme Widgets</title>
    <link rel="canonical" href="/widgets">
    <script type="application/ld+json">
      {"@context": "https://schema.org", "@graph": [{"@type": "Organization", "name": "Acme"}]}
    </script></head>
    <body><h1>Widgets</h1><a href="/about">About Acme</a></body></html>"#;
let facts = parse_page(html, &page_url);
assert_eq!(facts.title.as_deref(), Some("Acme Widgets"));
assert_eq!(facts.json_ld.types, ["Organization"]);
assert_eq!(facts.links[0].scope, LinkScope::Internal);

let robots = RobotsTxt::parse("User-agent: GPTBot\nDisallow: /\n\nUser-agent: *\nAllow: /\n");
let blocked: Vec<&str> = bots_in(BotCategory::AiTraining)
    .filter(|known| !robots.is_allowed(known.token, "/"))
    .map(|known| known.token)
    .collect();
assert_eq!(blocked, ["GPTBot"]);

let sitemap = parse_sitemap("<urlset><url><loc>https://example.com/widgets</loc></url></urlset>")?;
assert_eq!(sitemap.entries[0].loc, "https://example.com/widgets");
# Ok::<(), Box<dyn std::error::Error>>(())
```
