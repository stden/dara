//! Numbering pass: chapter/section/figure/table/equation counters and reference
//! indexing (`label -> resolved text`, bibliography key -> `[N]`).
//!
//! Performs a single pass over the `Document` IR in rendering order, producing
//! [`NumberingState`] lookup tables used by `document_builder` to format prefixes,
//! resolve `@ref` hyperlinks, and assign sequential `[N]` bibliography numbers.

use std::collections::HashMap;

use crate::ir::{Block, Document, Run};

/// Resolved reference label entry holding short `label`, `full_text`, inline
/// `ref_text` (e.g. `(1.2)` for equations), and block `prefix`.
#[derive(Debug, Clone, Default)]
pub struct ResolvedLabel {
    /// Short numeric or alphanumeric code (for example `1.2` or letter prefix).
    pub label: String,
    /// Full human-readable form (used in reports and tests).
    pub full_text: String,
    /// Replacement text when resolving `@label` inline. Figures/tables supply their
    /// noun in surrounding prose so only the number is inserted; equations keep `(...)`.
    pub ref_text: String,
    /// Prefix prepended when rendering the target block (for example heading number `1.2`).
    pub prefix: String,
}

/// Global numbering counters and label/citation lookup maps.
#[derive(Debug, Default, Clone)]
pub struct NumberingState {
    /// `label -> ResolvedLabel` map for `@ref` resolution.
    pub labels: HashMap<String, ResolvedLabel>,
    /// Bibliography key -> sequential `[N]` index.
    pub cite_index: HashMap<String, u32>,
    /// Global counters across the document.
    pub chapter: u32,
    pub figure: u32,
    pub table: u32,
    pub equation: u32,
    pub source: u32,
}

/// Per-chapter counters reset at each numbered level-1 heading.
#[derive(Default)]
struct PerChapter {
    section: u32,
    figure: u32,
    table: u32,
    equation: u32,
}

/// Single numbering pass over a normalized [`Document`]. Switches to lettered
/// appendix numbering once an unnumbered appendix heading (`numbered = false`) is seen.
pub fn assign_numbers(doc: &mut Document) -> NumberingState {
    let mut s = NumberingState::default();
    let mut chap = PerChapter::default();
    let mut appendix_letter: Option<String> = None;

    for block in &mut doc.blocks {
        match block {
            Block::Heading {
                level,
                runs,
                label,
                numbered,
            } => {
                let text = runs_plain_text(runs);
                if *level == 1 {
                    if *numbered {
                        s.chapter += 1;
                        chap = PerChapter::default();
                        appendix_letter = None;
                        if let Some(lbl) = label {
                            s.labels.insert(
                                lbl.clone(),
                                ResolvedLabel {
                                    label: format!("{}", s.chapter),
                                    full_text: format!("глава {}", s.chapter),
                                    ref_text: format!("глава {}", s.chapter),
                                    prefix: format!("{}.", s.chapter),
                                },
                            );
                        }
                    } else if let Some(letter) = parse_appendix_letter(&text) {
                        // Start a lettered appendix section.
                        chap = PerChapter::default();
                        appendix_letter = Some(letter.clone());
                        if let Some(lbl) = label {
                            s.labels.insert(
                                lbl.clone(),
                                ResolvedLabel {
                                    label: letter.clone(),
                                    full_text: format!("приложение {}", letter),
                                    ref_text: format!("приложение {}", letter),
                                    prefix: String::new(),
                                },
                            );
                        }
                    } else if let Some(lbl) = label {
                        // Unnumbered H1 (Introduction, Conclusion, etc.)
                        s.labels.insert(
                            lbl.clone(),
                            ResolvedLabel {
                                label: text.clone(),
                                full_text: text.clone(),
                                ref_text: text.clone(),
                                prefix: String::new(),
                            },
                        );
                    }
                } else if *level == 2 && !*numbered {
                    if let Some(letter) = parse_appendix_letter(&text) {
                        chap = PerChapter::default();
                        appendix_letter = Some(letter.clone());
                        if let Some(lbl) = label {
                            s.labels.insert(
                                lbl.clone(),
                                ResolvedLabel {
                                    label: letter.clone(),
                                    full_text: format!("приложение {}", letter),
                                    ref_text: format!("приложение {}", letter),
                                    prefix: String::new(),
                                },
                            );
                        }
                    }
                } else if *level == 2 && *numbered {
                    chap.section += 1;
                    let prefix = match &appendix_letter {
                        Some(l) => format!("{}.{}", l, chap.section),
                        None => format!("{}.{}", s.chapter, chap.section),
                    };
                    if let Some(lbl) = label {
                        s.labels.insert(
                            lbl.clone(),
                            ResolvedLabel {
                                label: prefix.clone(),
                                full_text: format!("§ {}", prefix),
                                ref_text: prefix.clone(),
                                prefix: format!("{} ", prefix),
                            },
                        );
                    }
                }
                // Headings deeper than H2 are left unnumbered.
            }

            Block::Figure { label, number, .. } => {
                chap.figure += 1;
                s.figure += 1;
                let num = match &appendix_letter {
                    Some(l) => format!("{}.{}", l, chap.figure),
                    None if s.chapter > 0 => format!("{}.{}", s.chapter, chap.figure),
                    None => format!("{}", s.figure),
                };
                *number = Some(num.clone());
                if let Some(lbl) = label {
                    s.labels.insert(
                        lbl.clone(),
                        ResolvedLabel {
                            label: num.clone(),
                            full_text: format!("рисунок {}", num),
                            ref_text: num.clone(),
                            prefix: format!("Рисунок {}", num),
                        },
                    );
                }
            }

            Block::Table {
                caption,
                label,
                number,
                ..
            } => {
                if caption.is_none() && label.is_none() {
                    continue;
                }
                chap.table += 1;
                s.table += 1;
                let num = match &appendix_letter {
                    Some(l) => format!("{}.{}", l, chap.table),
                    None if s.chapter > 0 => format!("{}.{}", s.chapter, chap.table),
                    None => format!("{}", s.table),
                };
                *number = Some(num.clone());
                if let Some(lbl) = label {
                    s.labels.insert(
                        lbl.clone(),
                        ResolvedLabel {
                            label: num.clone(),
                            full_text: format!("таблица {}", num),
                            ref_text: num.clone(),
                            prefix: format!("Таблица {}", num),
                        },
                    );
                }
            }

            Block::Equation { label, number, .. } => {
                chap.equation += 1;
                s.equation += 1;
                let num = match &appendix_letter {
                    Some(l) => format!("{}.{}", l, chap.equation),
                    None if s.chapter > 0 => format!("{}.{}", s.chapter, chap.equation),
                    None => format!("{}", s.equation),
                };
                *number = Some(num.clone());
                if let Some(lbl) = label {
                    s.labels.insert(
                        lbl.clone(),
                        ResolvedLabel {
                            label: num.clone(),
                            // Parenthesized number matching Typst `@eq_X` reference style.
                            full_text: format!("({})", num),
                            ref_text: format!("({})", num),
                            prefix: num.clone(),
                        },
                    );
                }
            }

            Block::BibItem(entry) => {
                s.source += 1;
                s.cite_index.insert(entry.key.clone(), s.source);
                s.labels.insert(
                    entry.key.clone(),
                    ResolvedLabel {
                        label: format!("{}", s.source),
                        full_text: format!("[{}]", s.source),
                        ref_text: format!("[{}]", s.source),
                        prefix: String::new(),
                    },
                );
            }

            // Other blocks do not allocate numbers; any inline refs are resolved by builders.
            _ => {}
        }
    }

    s
}

/// Extract plain text from runs to detect appendix headings.
fn runs_plain_text(runs: &[Run]) -> String {
    let mut s = String::new();
    for r in runs {
        if let Run::Text { text, .. } = r {
            s.push_str(text);
        }
    }
    s
}

/// Parse appendix designation letter from an appendix heading (returns `None` if absent).
fn parse_appendix_letter(text: &str) -> Option<String> {
    let trimmed = text.trim();
    let lower = trimmed.to_lowercase();
    let prefix = "приложение";
    if !lower.starts_with(prefix) {
        return None;
    }
    let after = trimmed[prefix.len()..].trim();
    // Take the leading token after the appendix keyword as the appendix letter.
    let letter = after
        .split_whitespace()
        .next()?
        .trim_end_matches(|c: char| !c.is_alphanumeric());
    if letter.is_empty() {
        None
    } else {
        Some(letter.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{Block, Document, Run};

    fn h1(text: &str, label: Option<&str>, numbered: bool) -> Block {
        Block::Heading {
            level: 1,
            runs: vec![Run::text(text)],
            label: label.map(String::from),
            numbered,
        }
    }
    fn h2(text: &str, label: Option<&str>, numbered: bool) -> Block {
        Block::Heading {
            level: 2,
            runs: vec![Run::text(text)],
            label: label.map(String::from),
            numbered,
        }
    }
    fn fig(label: Option<&str>) -> Block {
        Block::Figure {
            caption: Some(vec![Run::text("c")]),
            body: vec![],
            label: label.map(String::from),
            number: None,
        }
    }
    fn table(label: Option<&str>, caption: Option<&str>) -> Block {
        Block::Table {
            header: crate::tables::TableHeader::Present,
            borders: crate::tables::TableBorders::Visible,
            columns: vec![],
            rows: Vec::new(),
            caption: caption.map(|text| vec![Run::text(text)]),
            label: label.map(String::from),
            number: None,
        }
    }

    #[test]
    fn chapters_increment_and_subsections_reset() {
        let doc = Document {
            blocks: vec![
                h1("Глава 1", Some("ch1"), true),
                h2("§1.1", Some("s11"), true),
                h2("§1.2", Some("s12"), true),
                h1("Глава 2", Some("ch2"), true),
                h2("§2.1", Some("s21"), true),
            ],
        };
        let mut doc = doc;
        let st = assign_numbers(&mut doc);
        assert_eq!(st.chapter, 2);
        assert_eq!(st.labels["ch1"].label, "1");
        assert_eq!(st.labels["s11"].label, "1.1");
        assert_eq!(st.labels["s12"].label, "1.2");
        assert_eq!(st.labels["ch2"].label, "2");
        assert_eq!(st.labels["s21"].label, "2.1");
    }

    #[test]
    fn figures_get_chapter_prefixed_numbers() {
        let doc = Document {
            blocks: vec![
                h1("Глава 1", None, true),
                fig(Some("f1")),
                fig(Some("f2")),
                h1("Глава 2", None, true),
                fig(Some("f3")),
            ],
        };
        let mut doc = doc;
        let st = assign_numbers(&mut doc);
        assert_eq!(st.labels["f1"].label, "1.1");
        assert_eq!(st.labels["f2"].label, "1.2");
        assert_eq!(st.labels["f3"].label, "2.1");
        assert_eq!(st.labels["f1"].full_text, "рисунок 1.1");
    }

    #[test]
    fn captionless_tables_do_not_consume_table_numbers() {
        let doc = Document {
            blocks: vec![
                h2("Приложение В", None, false),
                table(Some("tab-raw"), Some("Сырые источники")),
                table(None, None),
                table(Some("tab-report"), Some("Таблицы отчёта")),
            ],
        };
        let mut doc = doc;
        let st = assign_numbers(&mut doc);

        assert_eq!(st.labels["tab-raw"].label, "В.1");
        assert_eq!(
            st.labels["tab-report"].label, "В.2",
            "таблица-продолжение без подписи не должна давать пропуск в нумерации"
        );
    }

    #[test]
    fn appendix_uses_letter_prefix() {
        let doc = Document {
            blocks: vec![
                h1("Глава 1", None, true),
                fig(Some("f-main")),
                h1("Приложение А — Тест", Some("app-a"), false),
                fig(Some("f-app")),
            ],
        };
        let mut doc = doc;
        let st = assign_numbers(&mut doc);
        assert_eq!(st.labels["f-main"].label, "1.1");
        assert_eq!(st.labels["f-app"].label, "А.1");
        assert_eq!(st.labels["app-a"].label, "А");
    }

    #[test]
    fn bibitems_get_sequential_indices() {
        let doc = Document {
            blocks: vec![
                Block::BibItem(crate::ir::BibEntry {
                    key: "a".into(),
                    runs: vec![Run::text("first")],
                }),
                Block::BibItem(crate::ir::BibEntry {
                    key: "b".into(),
                    runs: vec![Run::text("second")],
                }),
            ],
        };
        let mut doc = doc;
        let st = assign_numbers(&mut doc);
        assert_eq!(st.cite_index["a"], 1);
        assert_eq!(st.cite_index["b"], 2);
        assert_eq!(st.labels["a"].full_text, "[1]");
    }

    #[test]
    fn appendix_headings_and_unlabeled_blocks_cover_all_numbering_paths() {
        let mut doc = Document {
            blocks: vec![
                // Chapter 0 figure, equation, and labeled/unlabeled tables before any chapter
                fig(None),
                Block::Table {
                    header: crate::tables::TableHeader::Absent,
                    borders: crate::tables::TableBorders::Visible,
                    columns: vec![crate::tables::ColSpec::Auto],
                    rows: Vec::new(),
                    caption: Some(vec![Run::text("До главы")]),
                    label: None,
                    number: None,
                },
                Block::Equation {
                    math: crate::math_handler::MathNode::Ident("e".into()),
                    label: None,
                    number: None,
                },
                // Unlabeled H1 non-appendix & unlabeled H1 appendix
                h1("Введение", None, false),
                h1("Приложение Б", None, false),
                // Labeled H2 appendix, unlabeled H2 appendix, and numbered H2 inside appendix
                Block::Heading {
                    level: 2,
                    runs: vec![Run::text("Приложение В — Данные")],
                    label: Some("app-v".into()),
                    numbered: false,
                },
                Block::Heading {
                    level: 2,
                    runs: vec![Run::text("Приложение Г")],
                    label: None,
                    numbered: false,
                },
                Block::Heading {
                    level: 2,
                    runs: vec![Run::text("Раздел"), Run::LineBreak],
                    label: Some("app-sec".into()),
                    numbered: true,
                },
                Block::Equation {
                    math: crate::math_handler::MathNode::Ident("q".into()),
                    label: Some("eq-app".into()),
                    number: None,
                },
            ],
        };
        let st = assign_numbers(&mut doc);
        assert_eq!(st.labels["app-v"].label, "В");
        assert_eq!(st.labels["app-sec"].label, "Г.1");
        assert_eq!(st.labels["eq-app"].label, "Г.1");
        assert_eq!(parse_appendix_letter("Приложение   "), None);
        assert_eq!(parse_appendix_letter("Приложение —"), None);

        // Unnumbered level-2 heading without the appendix prefix + numbered H2 with label None + PageBreak
        let mut h2_doc = Document {
            blocks: vec![
                Block::Heading {
                    level: 2,
                    runs: vec![Run::text("Без номера")],
                    label: None,
                    numbered: false,
                },
                Block::Heading {
                    level: 2,
                    runs: vec![Run::text("С номером без метки")],
                    label: None,
                    numbered: true,
                },
                Block::PageBreak,
            ],
        };
        let st2 = assign_numbers(&mut h2_doc);
        assert!(st2.labels.is_empty());
    }
}
