//! Проход нумерации: счётчики глав/§/рисунков/таблиц/формул и индексация
//! ссылок (label → resolved text, bibliography key → `[N]`).
//!
//! По мотивам `tools/typst2docx/numbering.py`. Реализация одного прохода
//! по `Document`-IR — в той же последовательности, в которой блоки будут
//! отрисованы. На выходе — таблицы [`NumberingState`], которые используются
//! `document_builder::build_docx_with_state` для:
//!   * подстановки префиксов «Рисунок 1.2», «Таблица А.1», «(2.3)»;
//!   * разрешения Run::Ref → текст «рисунок 1.2» с гиперссылкой;
//!   * рендеринга Run::Cite/BibItem с порядковым номером `[N]`.
//!
//! ВКР по 5-07 требует:
//!   1) ГЛАВА 1, ГЛАВА 2 — арабская нумерация без точки в заголовке;
//!   2) §1.1, §1.2 — два числа: глава.параграф;
//!   3) Рисунок/Таблица/Формула — три числа в основном тексте, в приложениях
//!      — буквенный префикс «Приложение А», «Рисунок А.1».
//!
//! Текст подписей собирается заранее, чтобы билдер не тащил счётчики и
//! карту меток внутри.

use std::collections::HashMap;

use crate::ir::{Block, Document, Run};

/// Карта label → результат: «полный» текст для подстановки в @ref и
/// краткий «label» (для номера «1.2»). Предложение разделять полезно
/// потому, что captions выводят полную форму («Рисунок 1.2»), а формулы —
/// только число в скобках.
#[derive(Debug, Clone, Default)]
pub struct ResolvedLabel {
    /// Просто число / буквенно-числовой код (например, `1.2` или `А.1`).
    pub label: String,
    /// Полная форма подписи, например `рисунок 1.2`, `таблица 2.1`,
    /// `(3.5)` для формулы. Используется в отчётности и тестах.
    pub full_text: String,
    /// Текст, которым заменяется `@label` в беглом тексте.
    ///
    /// Для рисунков и таблиц автор уже пишет supplement словами
    /// («рис. @fig», «в таблице @tab»), поэтому сюда кладётся только номер.
    /// Для формул оставляем скобки: `@eq` → `(1.2)`.
    pub ref_text: String,
    /// Префикс, который нужно вставить в начало рендеринга самого блока
    /// (например, нумерационный код заголовка `1.2`). Для подписей
    /// рисунков/таблиц префикс уже включён в caption builder’ом.
    pub prefix: String,
}

/// Глобальное состояние счётчиков и карт.
#[derive(Debug, Default, Clone)]
pub struct NumberingState {
    /// label → ResolvedLabel (для @ref).
    pub labels: HashMap<String, ResolvedLabel>,
    /// Bibliography key → порядковый номер для `[N]`.
    pub cite_index: HashMap<String, u32>,
    /// Полезно для отчётности.
    pub chapter: u32,
    pub figure: u32,
    pub table: u32,
    pub equation: u32,
    pub source: u32,
}

/// Промежуточный счётчик для одной главы. Сбрасывается при каждом
/// новом H1.
#[derive(Default)]
struct PerChapter {
    section: u32,
    figure: u32,
    table: u32,
    equation: u32,
}

/// Один проход по документу. Возвращает заполненное состояние.
///
/// Вход — нормализованный `Document`, в котором заголовки уже знают свой
/// `numbered: bool` и опциональный `label`. Если у документа есть
/// «Приложение А», его level=1 + `numbered=false` + label=`"appendix-a"` —
/// тогда мы переключаемся в режим буквенной нумерации, и все последующие
/// рисунки/таблицы получат префикс `А.`.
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
                        // Заголовок «Приложение А» — заводим буквенную главу.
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
                        // H1 без нумерации (ВВЕДЕНИЕ, ЗАКЛЮЧЕНИЕ, …)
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
                // Глубже H3+ нумерация для ВКР не используется.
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
                            // Эквивалент typst-рендера @eq_X — только номер
                            // в скобках. Слово «формула/-е/-ы» автор
                            // подставляет в нужном падеже сам, чтобы текст
                            // соглашался по русской грамматике.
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

            // Прочие блоки — нумерация их не касается, но могут содержать
            // вложенные ссылки. Здесь не разворачиваем — это делает builder.
            _ => {}
        }
    }

    s
}

/// Извлечь plain-текст из вектора runs (без форматирования). Используется,
/// чтобы понять, что заголовок выглядит как «Приложение А».
fn runs_plain_text(runs: &[Run]) -> String {
    let mut s = String::new();
    for r in runs {
        if let Run::Text { text, .. } = r {
            s.push_str(text);
        }
    }
    s
}

/// «Приложение А» / «Приложение А — Title» → Some("А").
fn parse_appendix_letter(text: &str) -> Option<String> {
    let trimmed = text.trim();
    let lower = trimmed.to_lowercase();
    let prefix = "приложение";
    if !lower.starts_with(prefix) {
        return None;
    }
    let after = trimmed[prefix.len()..].trim();
    // Берём первое «слово» — это либо буква, либо «А.1» (что мы не ожидаем
    // тут — тут именно заголовок приложения).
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

        // Unnumbered level-2 heading not starting with Приложение (line 152) + numbered H2 with label None + PageBreak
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
