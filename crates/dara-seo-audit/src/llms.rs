//! Parser for `llms.txt` Generative Engine Optimization (GEO) manifests.

use serde::{Deserialize, Serialize};

/// Markdown link entry inside an `llms.txt` section (`- [Title](URL): Description`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LlmsLink {
    pub title: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// Level-2 section (`## Heading`) inside an `llms.txt` document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LlmsSection {
    pub heading: String,
    pub links: Vec<LlmsLink>,
}

/// Structured representation of an `llms.txt` manifest.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LlmsDocument {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    pub sections: Vec<LlmsSection>,
}

fn parse_markdown_link(line: &str) -> Option<LlmsLink> {
    let item = line.strip_prefix("- [")?;
    let (title, rest) = item.split_once("](")?;
    let (url, tail) = rest.split_once(')')?;
    let desc = tail
        .trim()
        .strip_prefix(':')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    Some(LlmsLink {
        title: title.trim().to_string(),
        url: url.trim().to_string(),
        description: desc,
    })
}

/// Parse an `llms.txt` markdown manifest into title, blockquote summary, and link sections.
#[must_use]
pub fn parse_llms_txt(raw: &str) -> LlmsDocument {
    let mut doc = LlmsDocument::default();
    let mut current_section: Option<LlmsSection> = None;

    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(title) = trimmed.strip_prefix("# ") {
            if doc.title.is_none() {
                doc.title = Some(title.trim().to_string());
            }
        } else if let Some(quote) = trimmed.strip_prefix("> ") {
            if doc.summary.is_none() {
                doc.summary = Some(quote.trim().to_string());
            }
        } else if let Some(heading) = trimmed.strip_prefix("## ") {
            if let Some(prev) = current_section.take() {
                doc.sections.push(prev);
            }
            current_section = Some(LlmsSection {
                heading: heading.trim().to_string(),
                links: Vec::new(),
            });
        } else if let Some(link) = parse_markdown_link(trimmed) {
            if let Some(section) = current_section.as_mut() {
                section.links.push(link);
            }
        }
    }

    if let Some(section) = current_section {
        doc.sections.push(section);
    }
    doc
}
