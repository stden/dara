#![forbid(unsafe_code)]
//! Pure, offline SEO and GEO parsing primitives.
//!
//! The crate turns documents that a crawler has already fetched into plain facts.
//! It performs no network I/O and contains no audit rules or messages: deciding
//! what a fact means for a site is left to the caller.
//!
//! - [`parse_page`]: title, meta tags, canonical, `hreflang`, headings, links,
//!   images, JSON-LD, Open Graph / Twitter card meta, and visible word count.
//! - [`json_ld`]: JSON-LD block parsing and `@graph`-aware `@type` flattening.
//! - [`robots`]: RFC 9309 `robots.txt` parsing and allow/disallow decisions.
//! - [`sitemap`]: XML `urlset` and `sitemapindex` parsing.
//! - [`llms_txt`]: `llms.txt` title, summary, sections, and links.
//! - [`bots`]: a registry of crawlers whose user-agent tokens are publicly
//!   documented by their operators.
//!
//! ```
//! use dara_seo::{parse_page, robots::RobotsTxt, LinkScope, Url};
//!
//! let base = Url::parse("https://example.com/widgets")?;
//! let html = r#"<html lang="en"><title>Acme Widgets</title>
//!     <link rel="canonical" href="/widgets">
//!     <h1>Widgets</h1><a href="https://example.org/">Partner</a>"#;
//! let facts = parse_page(html, &base);
//! assert_eq!(facts.title.as_deref(), Some("Acme Widgets"));
//! assert_eq!(facts.canonical().map(Url::as_str), Some("https://example.com/widgets"));
//! assert_eq!(facts.links[0].scope, LinkScope::External);
//!
//! let robots = RobotsTxt::parse("User-agent: *\nDisallow: /private/\n");
//! assert!(!robots.is_allowed("ExampleBot", "/private/report"));
//! # Ok::<(), url::ParseError>(())
//! ```

pub mod bots;
pub mod json_ld;
pub mod llms_txt;
mod page;
pub mod robots;
pub mod sitemap;
mod text;

pub use page::{
    parse_page, parse_page_with_limits, Heading, Hreflang, Image, JsonLd, Link, LinkScope,
    PageFacts, PageLimits,
};
pub use text::looks_like_html;
pub use url::Url;

/// Compiles and runs the README example as a doctest.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
