//! IR → .docx через крейт `docx-rust` (типизированный OOXML-эмиттер).
//!
//! Параллельная альтернатива ручному `document_builder.rs`. Вводится
//! постепенно: при каждом вызове `build_docx_v2` собирается тот же
//! `IR Document`, но XML генерируется не строковой конкатенацией,
//! а через типы крейта (`Paragraph`, `Run`, `Table`, `Hyperlink`, …).
//!
//! Зачем v2:
//! 1. порядок дочерних элементов в `<w:pPr>` гарантируется крейтом
//!    (тот баг с `<w:ind>`/`<w:jc>` в футере, что нашёл .NET-линтер,
//!    в этой ветке невозможен по построению);
//! 2. ~50 % массовой логики (параграфы, runs, таблицы, ссылки, bookmarks)
//!    переходит в декларативный стиль и сжимается с ~3500 LoC ручного
//!    XML до ~1500 LoC билдера;
//! 3. OMML-математика остаётся ручным XML (`docx-rust` её не моделирует),
//!    но мы кладём её через `RunContent::Text` с `xml:space="preserve"`
//!    как «сырой оператор» — см. TODO ниже.
//!
//! Текущий объём v2 — минимальный: Heading, Paragraph, List. Остальные
//! блоки делегируем старому билдеру до полного покрытия (см.
//! `lib::compile_with_engine`).

use anyhow::Result;
use docx_rust::Docx;
use docx_rust::document::{BreakType, Paragraph, Run, TextSpace};
use docx_rust::formatting::{
    CharacterProperty, JustificationVal, ParagraphProperty, UnderlineStyle,
};

use crate::ir::{Block, Document as IrDocument, Run as IrRun};

/// Сборка .docx через `docx-rust`. Для блоков, ещё не поддержанных
/// типизированным путём, формируется заглушка-параграф `[unsupported: …]` —
/// она нужна на этапе постепенной миграции, чтобы при сравнении v1↔v2
/// расхождения легко локализовались по тексту.
pub fn build_docx_v2(doc: &IrDocument) -> Result<Vec<u8>> {
    let mut out = Docx::default();

    for block in &doc.blocks {
        match block {
            Block::Heading { level, runs, .. } => {
                out.document.push(heading_paragraph(*level, runs));
            }
            Block::Paragraph { runs, .. } => {
                out.document.push(body_paragraph(runs));
            }
            Block::List { kind, items } => {
                for item in items {
                    out.document.push(list_item_paragraph(*kind, &item.runs));
                }
            }
            // Пока ещё не портированы — отдаём явный маркер, чтобы он
            // был сразу заметен при ручной проверке document.docx.
            Block::Equation { .. } => {
                out.document.push(unsupported_marker("Equation"));
            }
            Block::Table { .. } => {
                out.document.push(unsupported_marker("Table"));
            }
            Block::Figure { .. } => {
                out.document.push(unsupported_marker("Figure"));
            }
            Block::Image { .. } => {
                out.document.push(unsupported_marker("Image"));
            }
            Block::PageBreak => {
                out.document
                    .push(Paragraph::default().push(Run::default().push_break(BreakType::Page)));
            }
            Block::HorizontalRule => {
                out.document.push(unsupported_marker("HorizontalRule"));
            }
            Block::BibItem(entry) => {
                out.document.push(body_paragraph(&entry.runs));
            }
            Block::Toc { .. } => {
                out.document.push(unsupported_marker("Toc"));
            }
            Block::Flowchart(_) => {
                // v2-эмиттер пока не умеет рисовать DrawingML-фигуры;
                // основной билдер (`document_builder.rs`) обрабатывает
                // Flowchart нативно. Маркер сохраняет позицию блока, чтобы
                // расхождение между v1 и v2 было видно построчно.
                out.document.push(unsupported_marker("Flowchart"));
            }
        }
    }

    let mut buf = std::io::Cursor::new(Vec::<u8>::new());
    write_docx_v2_to(&mut out, &mut buf).map(|()| buf.into_inner())
}

trait WriteSeek: std::io::Write + std::io::Seek {}
impl<T: std::io::Write + std::io::Seek> WriteSeek for T {}

fn write_docx_v2_to<'a>(out: &'a mut Docx<'a>, w: &mut dyn WriteSeek) -> Result<()> {
    out.write(w)
        .map_err(|e| anyhow::anyhow!("docx-rust: write failed: {e}"))?;
    Ok(())
}

// ─── параграфы ────────────────────────────────────────────────────────

/// Заголовок c `pStyle="Heading{level}"` — Word подхватит из styles.xml,
/// который сейчас отдаётся через `Styles::default`. На этапе portinga
/// отдельный модуль стилей будет добавлен; пока полагаемся на дефолт.
fn heading_paragraph<'a>(level: u8, runs: &'a [IrRun]) -> Paragraph<'a> {
    let style_id = format!("Heading{}", level.clamp(1, 6));
    Paragraph::default()
        .property(
            ParagraphProperty::default()
                .style_id(style_id)
                .justification(JustificationVal::Center),
        )
        .extend_runs(runs)
}

fn body_paragraph<'a>(runs: &'a [IrRun]) -> Paragraph<'a> {
    Paragraph::default()
        .property(ParagraphProperty::default().justification(JustificationVal::Both))
        .extend_runs(runs)
}

fn list_item_paragraph<'a>(kind: crate::ir::ListKind, runs: &'a [IrRun]) -> Paragraph<'a> {
    // Для списка применяем стиль (`ListBullet` / `ListNumber`).
    // Полноценная нумерация (`numPr`) появится отдельным шагом, когда
    // будет перенесён модуль `numbering.xml`.
    let style = kind.docx_style();
    Paragraph::default()
        .property(
            ParagraphProperty::default()
                .style_id(style)
                .justification(JustificationVal::Both),
        )
        .extend_runs(runs)
}

fn unsupported_marker<'a>(kind: &'a str) -> Paragraph<'a> {
    Paragraph::default().push(
        Run::default()
            .property(CharacterProperty::default().italics(true))
            .push_text((format!("[v2-unsupported: {kind}]"), TextSpace::Preserve)),
    )
}

// ─── ir::Run → docx-rust::Run ─────────────────────────────────────────

trait ParagraphExt<'a> {
    fn extend_runs(self, runs: &'a [IrRun]) -> Self;
}

impl<'a> ParagraphExt<'a> for Paragraph<'a> {
    fn extend_runs(mut self, runs: &'a [IrRun]) -> Self {
        for r in runs {
            match r {
                IrRun::Text { text, style, size } => {
                    let mut props = CharacterProperty::default();
                    if style.is_bold() {
                        props = props.bold(true);
                    }
                    if style.is_italic() {
                        props = props.italics(true);
                    }
                    if style.is_underline() {
                        props = props.underline(UnderlineStyle::Single);
                    }
                    // Явный кегль (#text(size:)) в половинках пункта → <w:sz>.
                    if let Some(half_points) = size {
                        props = props.size(*half_points as isize);
                    }
                    self = self.push(
                        Run::default()
                            .property(props)
                            .push_text((text.as_str(), TextSpace::Preserve)),
                    );
                }
                IrRun::LineBreak => {
                    self = self.push(Run::default().push_break(None::<BreakType>));
                }
                IrRun::InlineMath(_) => {
                    // OMML-формула пока не моделируется в docx-rust:
                    // на этом этапе вставляем плейсхолдер. Когда
                    // OMML-эмиттер из `math_handler` будет интегрирован,
                    // здесь появится `RunContent::Math(…)` через ручной XML.
                    self = self.push(
                        Run::default()
                            .property(CharacterProperty::default().italics(true))
                            .push_text(("[inline-math]", TextSpace::Preserve)),
                    );
                }
                IrRun::Code(text) => {
                    self = self.push(
                        Run::default()
                            .property(CharacterProperty::default())
                            .push_text((text.as_str(), TextSpace::Preserve)),
                    );
                }
                IrRun::Hyperlink { body, .. } => {
                    self = self.extend_runs(body);
                }
                IrRun::Ref { target } => {
                    self =
                        self.push(Run::default().push_text((target.as_str(), TextSpace::Preserve)));
                }
                IrRun::Cite { key } => {
                    self = self
                        .push(Run::default().push_text((format!("[{key}]"), TextSpace::Preserve)));
                }
                IrRun::CiteGroup { keys } => {
                    let joined = format!("[{}]", keys.join(", "));
                    self = self.push(Run::default().push_text((joined, TextSpace::Preserve)));
                }
            }
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{Block, Document as IrDocument, Run as IrRun};
    use std::io::Read;

    #[test]
    fn empty_document_writes_valid_zip() {
        let doc = IrDocument::default();
        let bytes = build_docx_v2(&doc).expect("build empty");
        assert!(!bytes.is_empty(), "empty doc must still produce a zip");
        // ZIP magic
        assert_eq!(&bytes[0..2], b"PK", "must be a zip archive");
    }

    #[test]
    fn heading_and_paragraph_round_trip() {
        let doc = IrDocument {
            blocks: vec![
                Block::Heading {
                    level: 1,
                    runs: vec![IrRun::text("Глава 1")],
                    label: None,
                    numbered: true,
                },
                Block::Paragraph {
                    runs: vec![IrRun::text("Тестовый абзац.")],
                    align: crate::ir::Align::Both,
                },
            ],
        };
        let bytes = build_docx_v2(&doc).expect("build heading+para");
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("docx zip");
        let mut document_xml = String::new();
        zip.by_name("word/document.xml")
            .expect("document.xml")
            .read_to_string(&mut document_xml)
            .expect("read document.xml");
        assert!(
            document_xml.contains("Heading1"),
            "document.xml does not contain expected heading: {document_xml}"
        );
    }

    #[test]
    fn build_docx_v2_covers_all_blocks_runs_and_write_error() {
        use crate::ir::{BibEntry, FlowchartSpec, ListItem, ListKind, TextStyle};
        use crate::math_handler::MathNode;
        use crate::tables::{ColSpec, TableBorders, TableHeader};

        let mut list_item = ListItem {
            runs: vec![
                IrRun::Text {
                    text: "styled".into(),
                    style: TextStyle::BoldItalicUnderline,
                    size: Some(24),
                },
                IrRun::LineBreak,
                IrRun::InlineMath(MathNode::Ident("x".into())),
                IrRun::Code("code".into()),
                IrRun::Hyperlink {
                    url: "https://example.com".into(),
                    body: vec![IrRun::text("link")],
                },
                IrRun::Ref {
                    target: "fig1".into(),
                },
                IrRun::Cite { key: "src1".into() },
                IrRun::CiteGroup {
                    keys: vec!["src1".into(), "src2".into()],
                },
            ],
            children: Vec::new(),
            child_list_kind: None,
        };
        list_item.runs.push(IrRun::text("plain"));

        let doc = IrDocument {
            blocks: vec![
                Block::List {
                    kind: ListKind::Ordered,
                    items: vec![list_item],
                },
                Block::Equation {
                    math: MathNode::Ident("y".into()),
                    label: None,
                    number: None,
                },
                Block::Table {
                    header: TableHeader::Absent,
                    borders: TableBorders::Visible,
                    columns: vec![ColSpec::Auto],
                    rows: Vec::new(),
                    caption: None,
                    label: None,
                    number: None,
                },
                Block::Figure {
                    caption: None,
                    body: Vec::new(),
                    label: None,
                    number: None,
                },
                Block::Image {
                    source_path: "a.png".into(),
                    alt: None,
                    extension: "png".into(),
                    bytes: Vec::new(),
                },
                Block::PageBreak,
                Block::HorizontalRule,
                Block::BibItem(BibEntry {
                    key: "src1".into(),
                    runs: vec![IrRun::text("Acme Ref.")],
                }),
                Block::Toc {
                    title_runs: Vec::new(),
                    depth: 3,
                },
                Block::Flowchart(FlowchartSpec {
                    nodes: Vec::new(),
                    edges: Vec::new(),
                    cell_w_cm: 4.0,
                    cell_h_cm: 1.6,
                }),
            ],
        };
        let bytes = build_docx_v2(&doc).expect("build v2 all variants");
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("docx zip");
        let mut xml = String::new();
        zip.by_name("word/document.xml")
            .expect("document.xml")
            .read_to_string(&mut xml)
            .expect("read xml");
        assert!(xml.contains("[inline-math]"));
        assert!(xml.contains("[v2-unsupported: Flowchart]"));

        struct FailingWriter;
        impl std::io::Write for FailingWriter {
            fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("disk full"))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        impl std::io::Seek for FailingWriter {
            fn seek(&mut self, _pos: std::io::SeekFrom) -> std::io::Result<u64> {
                Ok(0)
            }
        }
        let mut failing_doc = Docx::default();
        let mut fw = FailingWriter;
        let _ = std::io::Write::flush(&mut fw);
        assert!(write_docx_v2_to(&mut failing_doc, &mut fw).is_err());
    }
}
