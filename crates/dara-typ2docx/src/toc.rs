//! Генерация Table of Contents (Оглавление) для DOCX.
//!
//! По мотивам `tools/typst2docx/toc.py`. В Word оглавление — это
//! `<w:fldChar w:fldCharType="begin">` + инструкция-поле `TOC \o "1-3" \h \z \u`,
//! которое Word при открытии перерисовывает в живые ссылки. Чтобы заполнение
//! было видно ещё до первого «Update Field», мы перечисляем заголовки явными
//! абзацами с гиперссылками на bookmark’и.
//!
//! Этот модуль делает две вещи:
//! 1. Возвращает список TOC-записей (`collect_toc_entries`) — заголовки 1–3
//!    уровня в порядке появления, с разрешённым номером `1.2.3`, текстом и
//!    меткой bookmark’а.
//! 2. Эмитирует кусок OOXML, который кладётся в начало body
//!    (после титульного листа, перед основным содержанием) — пока заглушка
//!    из одного абзаца с заголовком «СОДЕРЖАНИЕ». Полная реализация
//!    появится после интеграции с `document_builder::DocxBuilder`.

use crate::ir::{Block, Document, Run};
use crate::numbering::NumberingState;

/// Одна запись содержания: уровень, номер (`1.2`), текст заголовка
/// и имя bookmark’а в DOCX.
///
/// `page` — номер страницы после layout. `None` означает «PAGEREF
/// останется с cached "1"», что вынудит читателя нажать F9 или поставить
/// LibreOffice `update_fields`. `Some(n)` — TOC валиден сразу при
/// открытии файла без post-processing.
#[derive(Debug, Clone)]
pub struct TocEntry {
    pub level: u8,
    pub number: String,
    pub text: String,
    pub bookmark: Option<String>,
    pub page: Option<u32>,
}

/// Собрать TOC из заголовков уровня 1–3. Если задан `layout`, для
/// каждого heading'а с label-ом подставляется реальный номер страницы;
/// иначе `entry.page = None` и writer выведет cached "1".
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
        // Без `layout` номера страниц не заполняем — writer выведет cached "1".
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
