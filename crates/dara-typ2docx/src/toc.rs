//! Table of Contents (TOC) generation for `.docx`.
//!
//! Word models a TOC as `<w:fldChar w:fldCharType="begin">` + field instruction
//! `TOC \o "1-3" \h \z \u`, refreshed into live links on document open. To make the
//! entries visible before an initial "Update Field", we also emit explicit
//! paragraphs linked to heading bookmarks.
//!
//! Responsibilities:
//! 1. [`collect_toc_entries`] collects level 1-3 headings in document order with
//!    resolved numbers (`1.2.3`), titles, and bookmark targets.
//! 2. The document builder emits the OOXML TOC paragraphs using those entries.

use crate::ir::{Block, Document, Run};
use crate::numbering::NumberingState;

/// Single TOC entry holding heading level, formatted number (`1.2`), text, and bookmark name.
///
/// `page` is populated after layout; `None` falls back to cached `"1"` in PAGEREF fields,
/// whereas `Some(n)` makes the TOC accurate immediately on open.
#[derive(Debug, Clone)]
pub struct TocEntry {
    pub level: u8,
    pub number: String,
    pub text: String,
    pub bookmark: Option<String>,
    pub page: Option<u32>,
}

/// Collect TOC entries from headings of level 1-3. Uses real page numbers from `layout`
/// when available; otherwise leaves `entry.page = None` so writers emit cached `"1"`.
pub fn collect_toc_entries(
    doc: &Document,
    state: &NumberingState,
    layout: Option<&crate::converter::LayoutInfo>,
) -> Vec<TocEntry> {
    let mut out = Vec::new();
    for block in &doc.blocks {
        if let Block::Heading {
            level, runs, label, ..
        } = block
            && *level <= 3
        {
            let text = plain_text(runs);
            let number = label
                .as_ref()
                .and_then(|l| state.labels.get(l))
                .map(|r| r.label.clone())
                .unwrap_or_default();
            let page = label
                .as_ref()
                .and_then(|l| layout.and_then(|li| li.label_to_page.get(l).copied()));
            out.push(TocEntry {
                level: *level,
                number,
                text,
                bookmark: label.clone(),
                page,
            });
        }
    }
    out
}

fn plain_text(runs: &[Run]) -> String {
    let mut s = String::new();
    for r in runs {
        if let Run::Text { text, .. } = r {
            s.push_str(text);
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{Block, Document, Run};
    use crate::numbering::assign_numbers;

    #[test]
    fn collects_levels_1_to_3() {
        let doc = Document {
            blocks: vec![
                Block::Heading {
                    level: 1,
                    runs: vec![Run::text("Глава 1")],
                    label: Some("c1".into()),
                    numbered: true,
                },
                Block::Heading {
                    level: 2,
                    runs: vec![Run::text("§1.1"), Run::Code("x".into())],
                    label: Some("s11".into()),
                    numbered: true,
                },
                Block::Heading {
                    level: 4,
                    runs: vec![Run::text("слишком глубоко")],
                    label: None,
                    numbered: true,
                },
            ],
        };
        let mut doc = doc;
        let st = assign_numbers(&mut doc);
        let toc = collect_toc_entries(&doc, &st, None);
        assert_eq!(toc.len(), 2);
        assert_eq!(toc[0].number, "1");
        assert_eq!(toc[1].number, "1.1");
        // Without `layout`, page numbers remain `None` and writers emit cached "1".
        assert_eq!(toc[0].page, None);
        assert_eq!(toc[1].page, None);
    }

    #[test]
    fn layout_info_fills_page_numbers() {
        use crate::converter::LayoutInfo;
        use std::collections::HashMap;

        let doc = Document {
            blocks: vec![
                Block::Heading {
                    level: 1,
                    runs: vec![Run::text("Введение")],
                    label: Some("vvedenie".into()),
                    numbered: false,
                },
                Block::Heading {
                    level: 1,
                    runs: vec![Run::text("Глава 1")],
                    label: Some("c1".into()),
                    numbered: true,
                },
            ],
        };
        let mut doc = doc;
        let st = assign_numbers(&mut doc);
        let layout = LayoutInfo {
            label_to_page: HashMap::from([("vvedenie".into(), 3), ("c1".into(), 7)]),
            total_pages: 60,
        };
        let toc = collect_toc_entries(&doc, &st, Some(&layout));
        assert_eq!(toc[0].page, Some(3));
        assert_eq!(toc[1].page, Some(7));
    }
}
