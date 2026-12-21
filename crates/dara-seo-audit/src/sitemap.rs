//! Lightweight `sitemap.xml` parser and structural validator.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use url::Url;

/// Single URL or child-sitemap entry parsed from XML.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SitemapEntry {
    pub loc: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lastmod: Option<String>,
}

/// Validation report returned by [`parse_sitemap_xml`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SitemapReport {
    pub is_index: bool,
    pub entries: Vec<SitemapEntry>,
    pub duplicate_urls: Vec<String>,
    pub non_https_urls: Vec<String>,
    pub invalid_urls: Vec<String>,
}

fn extract_tag_value<'a>(block: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = block.find(&open)? + open.len();
    let end = block[start..].find(&close)? + start;
    let trimmed = block[start..end].trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

/// Parse a `<urlset>` or `<sitemapindex>` XML document and flag duplicate, non-HTTPS, and malformed URLs.
#[must_use]
pub fn parse_sitemap_xml(xml: &str) -> SitemapReport {
    let is_index = xml.contains("<sitemapindex");
    let item_tag = if is_index { "sitemap" } else { "url" };
    let open_tag = format!("<{item_tag}");
    let close_tag = format!("</{item_tag}>");

    let mut report = SitemapReport {
        is_index,
        ..SitemapReport::default()
    };
    let mut seen = HashSet::new();
    let mut cursor = 0usize;

    while let Some(rel_start) = xml[cursor..].find(&open_tag) {
        let start = cursor + rel_start;
        let Some(rel_end) = xml[start..].find(&close_tag) else {
            break;
        };
        let block = &xml[start..start + rel_end];
        cursor = start + rel_end + close_tag.len();

        let Some(loc) = extract_tag_value(block, "loc") else {
            continue;
        };
        let lastmod = extract_tag_value(block, "lastmod").map(str::to_string);
        if !seen.insert(loc.to_string()) {
            report.duplicate_urls.push(loc.to_string());
        }
        match Url::parse(loc) {
            Ok(parsed) => {
                if parsed.scheme() != "https" {
                    report.non_https_urls.push(loc.to_string());
                }
            }
            Err(_) => {
                report.invalid_urls.push(loc.to_string());
            }
        }
        report.entries.push(SitemapEntry {
            loc: loc.to_string(),
            lastmod,
        });
    }

    report
}
