//! Lightweight dependency-free HTML SEO metadata extractor.

use serde::{Deserialize, Serialize};

/// Extracted on-page SEO signals from an HTML document.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HtmlSeoSummary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canonical: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub robots_meta: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub og_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub og_description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub og_image: Option<String>,
    pub h1s: Vec<String>,
    pub json_ld_count: usize,
    pub images_total: usize,
    pub images_missing_alt: usize,
    pub links: Vec<String>,
}

fn find_attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let needle_eq = format!("{name}=");
    let mut search_from = 0usize;
    while let Some(pos) = lower[search_from..].find(&needle_eq) {
        let abs = search_from + pos;
        let prev_ok = abs == 0
            || tag.as_bytes()[abs - 1].is_ascii_whitespace()
            || tag.as_bytes()[abs - 1] == b'/';
        search_from = abs + needle_eq.len();
        if !prev_ok {
            continue;
        }
        let rest = tag[search_from..].trim_start();
        if let Some(after_q) = rest.strip_prefix('"') {
            let end = after_q.find('"')?;
            return Some(after_q[..end].trim().to_string());
        }
        if let Some(after_sq) = rest.strip_prefix('\'') {
            let end = after_sq.find('\'')?;
            return Some(after_sq[..end].trim().to_string());
        }
        let end = rest
            .find(|c: char| c.is_ascii_whitespace() || c == '>')
            .unwrap_or(rest.len());
        return Some(rest[..end].trim().to_string());
    }
    None
}

fn strip_tags(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_tag = false;
    for ch in raw.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn collect_inner_text(html: &str, lower: &str, tag_name: &str) -> Vec<String> {
    let open = format!("<{tag_name}");
    let close = format!("</{tag_name}>");
    let mut out = Vec::new();
    let mut cursor = 0usize;
    while let Some(rel) = lower[cursor..].find(&open) {
        let start = cursor + rel;
        let after_name = start + open.len();
        let next_byte = lower.as_bytes().get(after_name).copied().unwrap_or(b' ');
        if next_byte != b'>' && !next_byte.is_ascii_whitespace() {
            cursor = after_name;
            continue;
        }
        let Some(rel_gt) = lower[after_name..].find('>') else {
            break;
        };
        let body_start = after_name + rel_gt + 1;
        let Some(rel_end) = lower[body_start..].find(&close) else {
            break;
        };
        let text = strip_tags(&html[body_start..body_start + rel_end]);
        if !text.is_empty() {
            out.push(text);
        }
        cursor = body_start + rel_end + close.len();
    }
    out
}

/// Extract core SEO metadata, Open Graph tags, headings, JSON-LD count, images, and links from HTML.
#[must_use]
pub fn extract_html_seo(html: &str) -> HtmlSeoSummary {
    let lower = html.to_ascii_lowercase();
    let mut summary = HtmlSeoSummary {
        title: collect_inner_text(html, &lower, "title").into_iter().next(),
        h1s: collect_inner_text(html, &lower, "h1"),
        ..HtmlSeoSummary::default()
    };

    let mut cursor = 0usize;
    while let Some(rel_lt) = html[cursor..].find('<') {
        let start = cursor + rel_lt;
        let Some(rel_gt) = html[start..].find('>') else {
            break;
        };
        let tag = &html[start + 1..start + rel_gt];
        cursor = start + rel_gt + 1;

        let tag_trimmed = tag.trim();
        let tag_name = tag_trimmed
            .split(|c: char| c.is_ascii_whitespace() || c == '/')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();

        match tag_name.as_str() {
            "html" => {
                summary.lang = find_attr(tag_trimmed, "lang").filter(|v| !v.is_empty());
            }
            "meta" => {
                let content = find_attr(tag_trimmed, "content").filter(|v| !v.is_empty());
                if let Some(name) = find_attr(tag_trimmed, "name") {
                    match name.to_ascii_lowercase().as_str() {
                        "description" => summary.description = content,
                        "robots" => summary.robots_meta = content,
                        _ => {}
                    }
                } else if let Some(prop) = find_attr(tag_trimmed, "property") {
                    match prop.to_ascii_lowercase().as_str() {
                        "og:title" => summary.og_title = content,
                        "og:description" => summary.og_description = content,
                        "og:image" => summary.og_image = content,
                        _ => {}
                    }
                }
            }
            "link" => {
                if find_attr(tag_trimmed, "rel")
                    .is_some_and(|r| r.eq_ignore_ascii_case("canonical"))
                {
                    summary.canonical = find_attr(tag_trimmed, "href").filter(|v| !v.is_empty());
                }
            }
            "script" => {
                if find_attr(tag_trimmed, "type")
                    .is_some_and(|t| t.eq_ignore_ascii_case("application/ld+json"))
                {
                    summary.json_ld_count += 1;
                }
            }
            "img" => {
                summary.images_total += 1;
                if find_attr(tag_trimmed, "alt").is_none() {
                    summary.images_missing_alt += 1;
                }
            }
            "a" => {
                if let Some(href) = find_attr(tag_trimmed, "href").filter(|v| !v.is_empty()) {
                    summary.links.push(href);
                }
            }
            _ => {}
        }
    }

    summary
}
