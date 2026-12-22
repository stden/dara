//! On-page facts extracted from one HTML document.

use std::collections::BTreeMap;

use serde_json::Value;
use url::Url;

mod scan;

const DEFAULT_MAX_INPUT_BYTES: usize = 4 * 1024 * 1024;
const DEFAULT_MAX_LIST_LEN: usize = 1_000;
const DEFAULT_MAX_TEXT_CHARS: usize = 1_000;

/// Bounds that keep [`parse_page_with_limits`] linear in time and memory on
/// hostile or oversized input. Whenever a bound discards data,
/// [`PageFacts::truncated`] is set.
///
/// The defaults are 4 MiB of input, 1,000 entries per list and 1,000
/// characters per text value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageLimits {
    /// HTML bytes read; the rest of the document is ignored.
    pub max_input_bytes: usize,
    /// Entries kept in each list or map (links, images, headings, `hreflang`
    /// alternates, canonicals, JSON-LD blocks, Open Graph and Twitter meta).
    pub max_list_len: usize,
    /// Characters kept in each text value (title, meta content, heading, link
    /// text, image `alt`).
    pub max_text_chars: usize,
}

impl Default for PageLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: DEFAULT_MAX_INPUT_BYTES,
            max_list_len: DEFAULT_MAX_LIST_LEN,
            max_text_chars: DEFAULT_MAX_TEXT_CHARS,
        }
    }
}

/// Facts about one HTML page.
///
/// Text values have their whitespace collapsed and HTML entities decoded.
/// For single-valued facts the first non-empty occurrence wins. URLs are
/// resolved against the page URL, or against the first `<base href>`; values
/// that cannot be resolved are dropped.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct PageFacts {
    /// `<title>` text, ignoring `<title>` inside `<svg>`.
    pub title: Option<String>,
    /// `<meta name="description">` content.
    pub meta_description: Option<String>,
    /// `<meta name="robots">` content, as written.
    pub meta_robots: Option<String>,
    /// `<meta name="viewport">` content.
    pub viewport: Option<String>,
    /// Lower-cased charset from `<meta charset>` or an `http-equiv` content type.
    pub charset: Option<String>,
    /// `<html lang>` value.
    pub html_lang: Option<String>,
    /// Every `<link rel="canonical">` target in document order.
    pub canonicals: Vec<Url>,
    /// `<link rel="alternate" hreflang>` alternates.
    pub hreflangs: Vec<Hreflang>,
    /// First `<link rel="icon">` target.
    pub favicon: Option<Url>,
    /// `<h1>`..`<h6>` headings in document order.
    pub headings: Vec<Heading>,
    /// `<a href>` links in document order.
    pub links: Vec<Link>,
    /// `<img>` elements in document order.
    pub images: Vec<Image>,
    /// `<script type="application/ld+json">` blocks.
    pub json_ld: JsonLd,
    /// `og:*` meta keyed by lower-cased property, such as `og:title`.
    pub open_graph: BTreeMap<String, String>,
    /// `twitter:*` meta keyed by lower-cased name, such as `twitter:card`.
    pub twitter: BTreeMap<String, String>,
    /// Words of visible text. Text inside `script`, `style`, `noscript`,
    /// `template`, `svg` and `title` is skipped, and every tag is treated as a
    /// word boundary.
    pub word_count: usize,
    /// `true` when a [`PageLimits`] bound discarded data.
    pub truncated: bool,
}

impl PageFacts {
    /// The first canonical URL, if any.
    #[must_use]
    pub fn canonical(&self) -> Option<&Url> {
        self.canonicals.first()
    }
}

/// A `<link rel="alternate" hreflang="...">` alternate.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Hreflang {
    /// Language/region code as written, such as `et` or `x-default`.
    pub lang: String,
    /// Resolved alternate URL.
    pub url: Url,
}

/// An `<h1>`..`<h6>` heading.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Heading {
    /// Heading level, `1` to `6`.
    pub level: u8,
    /// Visible text content; empty for an empty heading.
    pub text: String,
}

/// Where a link points relative to the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LinkScope {
    /// HTTP(S) link to the page's host; a leading `www.` is ignored on both sides.
    Internal,
    /// HTTP(S) link to another host.
    External,
    /// Non-HTTP(S) link (`mailto:`, `tel:`, `javascript:`) or an unresolvable `href`.
    Other,
}

/// An `<a href>` link.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Link {
    /// The `href` attribute as written.
    pub href: String,
    /// Resolved target, or `None` when `href` cannot be resolved.
    pub url: Option<Url>,
    /// Lower-cased `rel` tokens, such as `nofollow`.
    pub rel: Vec<String>,
    /// Internal, external or other.
    pub scope: LinkScope,
    /// Visible anchor text.
    pub text: String,
}

/// An `<img>` element.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Image {
    /// Resolved `src`, or `None` when missing or unresolvable.
    pub src: Option<Url>,
    /// `alt` text: `None` when the attribute is missing, `Some("")` when empty.
    pub alt: Option<String>,
}

/// JSON-LD found on a page.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct JsonLd {
    /// Successfully parsed blocks.
    pub blocks: Vec<Value>,
    /// Blocks that were empty or not valid JSON.
    pub invalid_blocks: usize,
    /// Distinct `@type` values of every node, including `@graph` members, in
    /// first-seen order. See [`crate::json_ld::json_ld_types`].
    pub types: Vec<String>,
}

/// Extracts [`PageFacts`] from `html` with [`PageLimits::default`].
///
/// `page_url` is the final URL of the document: relative URLs resolve against
/// it and links are classified as internal or external by its host.
#[must_use]
pub fn parse_page(html: &str, page_url: &Url) -> PageFacts {
    parse_page_with_limits(html, page_url, &PageLimits::default())
}

/// Extracts [`PageFacts`] from `html` within `limits`.
#[must_use]
pub fn parse_page_with_limits(html: &str, page_url: &Url, limits: &PageLimits) -> PageFacts {
    scan::scan(html, page_url, limits)
}
