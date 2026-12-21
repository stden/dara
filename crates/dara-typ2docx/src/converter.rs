//! Typst -> IR converter.
//!
//! Split into two phases:
//! 1. [`compile_project`]: evaluates the root `Source` with `typst_eval::eval`,
//!    returning the pre-layout `Content` tree and page-number layout map via `typst::compile`.
//! 2. [`walk_document`]: recursively walks `Content` into an IR [`Document`].

use anyhow::Result;
use comemo::Track;
use log::debug;
use std::collections::HashMap;
use typst::World;
use typst::diag::{SourceDiagnostic, Warned};
use typst::engine::{Route, Sink, Traced};
use typst::foundations::{Content, SequenceElem, StyleChain, StyledElem, Styles};
use typst::introspection::Introspector;
use typst::syntax::Source;
use typst_library::introspection::MetadataElem;
use typst_library::layout::{
    AlignElem, Alignment, BlockBody, BlockElem, BoxElem, GridCell, GridChild, GridElem, GridItem,
    HAlignment, PadElem, PagebreakElem, StackChild, StackElem,
};
use typst_library::loading::DataSource;
use typst_library::math::{AttachElem, EquationElem, FracElem, LrElem, PrimesElem, RootElem};
use typst_library::model::{
    CiteElem, Destination, EmphElem, EnumElem, EnumItem, FigureElem, HeadingElem, LinkElem,
    LinkTarget, ListElem, ListItem, OutlineElem, ParElem, ParbreakElem, RefElem, StrongElem,
    TableChild, TableElem, TableItem, TermItem, TermsElem,
};
use typst_library::text::{
    FontStyle, LinebreakElem, RawContent, RawElem, SmartQuoteElem, SpaceElem, TextElem,
    UnderlineElem as TextUnderlineElem,
};
use typst_library::visualize::{ImageElem, LineElem};

use crate::flowchart::flowchart_from_metadata_value;
use crate::ir::{
    Align, BibEntry, Block, Document, ListItem as IrListItem, ListKind, Run, TableCell, TextStyle,
};
use crate::math_handler::{self, MathNode};
use crate::tables::{ColSpec, TableBorders, TableHeader};

/// Output of phase 1 compilation.
pub struct CompiledProject {
    pub content: Content,
    pub layout: Option<LayoutInfo>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct LayoutInfo {
    pub label_to_page: HashMap<String, u32>,
    pub total_pages: u32,
}

pub fn compile_project(world: &dyn World) -> Result<CompiledProject> {
    // ── Eval → Content ──────────────────────────────────────────────────
    let main_source: Source = world
        .source(world.main())
        .map_err(|e| anyhow::anyhow!("чтение корневого Source: {e:?}"))?;

    let mut sink = Sink::new();
    let traced = Traced::default();
    let route = Route::default();

    let world_tracked = (world as &dyn World).track();
    let module = typst_eval::eval(
        world_tracked,
        world.library(),
        traced.track(),
        sink.track_mut(),
        route.track(),
        &main_source,
    )
    .map_err(|errors| format_errors("typst-eval", &errors))?;

    let content = module.content();
    debug!("получено Content из typst-eval");

    // ── Warnings ────────────────────────────────────────────────────────
    let warnings = sink.warnings().iter().map(format_diag).collect::<Vec<_>>();

    // ── typst::compile -> PAGEREF layout map ─────────────────────────────
    // Map `label -> page_number` for TOC emission so PAGEREF fields contain
    // actual page numbers immediately without requiring an external update pass.
    let mut layout: Option<LayoutInfo> = None;
    let Warned {
        output,
        warnings: _,
    } = typst::compile::<typst_layout::PagedDocument>(world);
    match output {
        Ok(paged) => layout = Some(extract_layout_info(&paged)),
        Err(errors) => {
            let msg = format_errors("typst-compile", &errors);
            log::warn!("typst::compile не сформировал PagedDocument: {msg}");
        }
    }

    Ok(CompiledProject {
        content,
        layout,
        warnings,
    })
}

/// Extract `label -> page_number` mappings from the `Introspector` of a `PagedDocument`.
/// Unlabeled elements are skipped; TOC emission falls back to `"1"` for missing keys.
fn extract_layout_info(doc: &typst_layout::PagedDocument) -> LayoutInfo {
    let mut map: HashMap<String, u32> = HashMap::new();
    let introspector = doc.introspector();
    let labelled = introspector.query_labelled();
    for (loc, label) in labelled
        .iter()
        .filter_map(|elem| elem.location().zip(elem.label()))
    {
        let page = introspector
            .page(loc)
            .map_or(1, std::num::NonZeroUsize::get);
        map.entry(label.resolve().to_string())
            .or_insert(page as u32);
    }
    log::info!(
        "[layout] introspector: {} labelled elems, {} unique labels mapped, {} pages",
        labelled.len(),
        map.len(),
        doc.pages().len()
    );
    log_layout_debug(&map, std::env::var_os("TYP2DOCX_DEBUG_LAYOUT").is_some());
    LayoutInfo {
        label_to_page: map,
        total_pages: doc.pages().len() as u32,
    }
}

fn log_layout_debug(map: &HashMap<String, u32>, enabled: bool) {
    if enabled {
        for (label, page) in map {
            eprintln!("[layout-debug] {label} → page {page}");
        }
    }
}

/// Format Typst diagnostics into a single `anyhow::Error`.
fn format_errors(phase: &str, errors: &[SourceDiagnostic]) -> anyhow::Error {
    let mut out = format!("{}: ошибки Typst:\n", phase);
    for (i, d) in errors.iter().enumerate() {
        out.push_str(&format!("  {}. {}\n", i + 1, d.message));
        for h in &d.hints {
            out.push_str(&format!("     подсказка: {}\n", h.v));
        }
    }
    anyhow::anyhow!(out)
}

fn format_diag(d: &SourceDiagnostic) -> String {
    d.message.to_string()
}

// ─── Phase 2: Content -> IR ──────────────────────────────────────────────

include!("converter/postprocess.rs");
include!("converter/walk.rs");
include!("converter/walk_helpers.rs");
include!("converter/helpers.rs");
include!("converter/inline.rs");
include!("converter/tables_images.rs");
include!("converter/math.rs");
include!("converter/bibliography.rs");

#[cfg(test)]
mod tests {
    use super::*;
    use typst::LibraryExt;
    use typst::foundations::{NativeElement, Packed};
    use typst::utils::{LazyHash, PicoStr};
    use typst_library::foundations::{Bytes, Datetime, Label};
    use typst_library::layout::{Abs, VAlignment};
    use typst_library::model::ParElem;
    use typst_library::text::{Font, FontBook};

    struct BrokenWorld {
        id: typst::syntax::FileId,
        lib: LazyHash<typst::Library>,
        book: LazyHash<FontBook>,
    }

    impl BrokenWorld {
        fn new() -> Self {
            Self {
                id: typst::syntax::RootedPath::new(
                    typst::syntax::VirtualRoot::Project,
                    typst::syntax::VirtualPath::new("main.typ").expect("main.typ vpath"),
                )
                .intern(),
                lib: LazyHash::new(typst::Library::default()),
                book: LazyHash::new(FontBook::new()),
            }
        }
    }

    impl World for BrokenWorld {
        fn library(&self) -> &LazyHash<typst::Library> {
            &self.lib
        }
        fn book(&self) -> &LazyHash<FontBook> {
            &self.book
        }
        fn main(&self) -> typst::syntax::FileId {
            self.id
        }
        fn source(&self, id: typst::syntax::FileId) -> typst::diag::FileResult<Source> {
            Err(typst::diag::FileError::NotFound(std::path::PathBuf::from(
                id.vpath().get_without_slash(),
            )))
        }
        fn file(&self, id: typst::syntax::FileId) -> typst::diag::FileResult<Bytes> {
            Err(typst::diag::FileError::NotFound(std::path::PathBuf::from(
                id.vpath().get_without_slash(),
            )))
        }
        fn font(&self, _index: usize) -> Option<Font> {
            None
        }
        fn today(&self, _offset: Option<typst::foundations::Duration>) -> Option<Datetime> {
            None
        }
    }

    #[test]
    fn compile_project_handles_source_error_layout_failure_hints_and_debug_log() {
        let _ = env_logger::builder()
            .is_test(true)
            .filter_level(log::LevelFilter::Trace)
            .try_init();
        let broken = BrokenWorld::new();
        assert!(compile_project(&broken).is_err());
        let _ = (broken.library(), broken.book());
        assert!(broken.file(broken.main()).is_err());
        assert!(broken.font(0).is_none());
        assert!(broken.today(None).is_none());

        // `context` defers evaluation until layout (`typst::compile`), so `eval` succeeds
        // and `typst::compile` fails and invokes `format_errors`.
        let tmp = tempfile::tempdir().expect("tempdir");
        let entry = tmp.path().join("main.typ");
        std::fs::write(&entry, "#context { panic(\"layout fail\") }").expect("write");
        let world = crate::world::ProjectWorld::new_with_options(
            tmp.path(),
            &entry,
            crate::world::WorldOptions {
                load_system_fonts: false,
            },
        )
        .expect("world");
        let compiled = compile_project(&world).expect("eval succeeds even if layout fails");
        assert!(compiled.layout.is_none());

        let diag = SourceDiagnostic::error(typst::syntax::Span::detached(), "test error")
            .with_hint("try checking syntax");
        let formatted = format_errors("phase", std::slice::from_ref(&diag)).to_string();
        assert!(formatted.contains("try checking syntax"));
        assert_eq!(format_diag(&diag), "test error");

        let mut map = HashMap::new();
        map.insert("lbl".to_string(), 2);
        log_layout_debug(&map, true);

        assert!(bibentry_from_args("k", &Content::empty()).is_none());
    }

    #[test]
    fn helpers_math_inline_walk_and_postprocess_cover_edge_branches() {
        // Helpers: ServiceHeadingKind + uppercase + trim + align + images
        assert_eq!(ServiceHeadingKind::Contents.bookmark_slug(), None);
        for (txt, slug) in [
            ("ОПРЕДЕЛЕНИЯ, ОБОЗНАЧЕНИЯ И СОКРАЩЕНИЯ", Some("definitions")),
            ("ЗАКЛЮЧЕНИЕ", Some("zaklyuchenie")),
            ("СПИСОК ИСПОЛЬЗУЕМЫХ ИСТОЧНИКОВ", Some("sources")),
            ("ПРИЛОЖЕНИЯ", Some("prilozhenie")),
        ] {
            assert_eq!(service_heading_slug(txt), slug.map(str::to_string));
        }

        let mut runs = vec![
            Run::text("  "),
            Run::Hyperlink {
                url: "https://example.com".into(),
                body: vec![Run::Code("code".into())],
            },
            Run::LineBreak,
            Run::Ref { target: "r".into() },
            Run::text("  "),
        ];
        trim_run_text_edges(&mut runs);
        uppercase_text_runs(&mut runs);
        assert!(runs_plain_text(&runs).contains("CODE"));

        let mut edge_runs = vec![Run::text("  hello  ")];
        trim_run_text_edges(&mut edge_runs);
        assert_eq!(runs_plain_text(&edge_runs), "hello");

        assert_eq!(
            align_from(Alignment::Both(HAlignment::Start, VAlignment::Top)),
            Some(Align::Left)
        );
        assert_eq!(
            align_from(Alignment::H(HAlignment::End)),
            Some(Align::Right)
        );
        assert_eq!(align_from(Alignment::V(VAlignment::Top)), None);

        assert_eq!(normalize_image_extension("jpeg"), "jpg");
        assert_eq!(normalize_image_extension("svgz"), "svg");
        assert_eq!(normalize_image_extension("png"), "png");
        assert_eq!(infer_image_extension(b"\x89PNG\r\n\x1a\n"), "png");
        assert_eq!(infer_image_extension(b"\xff\xd8\xff"), "jpg");
        assert_eq!(infer_image_extension(b"GIF89a"), "gif");
        assert_eq!(infer_image_extension(b"  <svg/>"), "svg");
        assert_eq!(infer_image_extension(b"binary-data"), "bin");

        // Postprocess: split_text_for_cites (unclosed, empty payload), expand_cite_sentinels in Hyperlink/List/Table/Figure/BibItem
        let sentinel_text = format!(
            "A {}   {} B {} unclosed",
            crate::prep::CITE_OPEN,
            crate::prep::CITE_CLOSE,
            crate::prep::CITE_OPEN
        );
        let expanded = split_text_for_cites(&sentinel_text, TextStyle::Normal, None);
        assert!(
            expanded
                .iter()
                .any(|r| matches!(r, Run::Text { text, .. } if text.contains("unclosed")))
        );

        let mark = format!(
            "See {}k1{}",
            crate::prep::CITE_OPEN,
            crate::prep::CITE_CLOSE
        );
        let mut doc = Document {
            blocks: vec![
                Block::Heading {
                    level: 2,
                    runs: vec![Run::text("Раздел")],
                    label: None,
                    numbered: true,
                },
                Block::Heading {
                    level: 1,
                    runs: vec![Run::text("Приложения")],
                    label: None,
                    numbered: false,
                },
                Block::Heading {
                    level: 2,
                    runs: vec![Run::text("Прил 1")],
                    label: None,
                    numbered: false,
                },
                Block::Heading {
                    level: 1,
                    runs: vec![Run::text("Основной конец")],
                    label: None,
                    numbered: true,
                },
                Block::Paragraph {
                    runs: vec![Run::Hyperlink {
                        url: "https://example.com".into(),
                        body: vec![Run::text(mark.clone())],
                    }],
                    align: Align::Left,
                },
                Block::List {
                    kind: ListKind::Unordered,
                    items: vec![
                        IrListItem {
                            runs: vec![Run::text("   ")],
                            children: Vec::new(),
                            child_list_kind: None,
                        },
                        IrListItem {
                            runs: vec![Run::text("Item")],
                            children: Vec::new(),
                            child_list_kind: None,
                        },
                    ],
                },
                Block::Paragraph {
                    runs: vec![Run::text("   ")],
                    align: Align::Left,
                },
                Block::Paragraph {
                    runs: vec![
                        Run::text("где: a — alpha"),
                        Run::LineBreak,
                        Run::text("b — beta."),
                    ],
                    align: Align::Left,
                },
                Block::Table {
                    header: TableHeader::Absent,
                    borders: TableBorders::Visible,
                    columns: vec![ColSpec::Auto],
                    rows: vec![vec![TableCell {
                        runs: vec![Run::text(mark.clone())],
                        align: Align::Left,
                    }]],
                    caption: Some(vec![Run::text(mark.clone())]),
                    label: None,
                    number: None,
                },
                Block::Figure {
                    caption: Some(vec![Run::text(mark.clone())]),
                    body: vec![
                        Block::Paragraph {
                            runs: vec![Run::text(mark.clone())],
                            align: Align::Left,
                        },
                        Block::List {
                            kind: ListKind::Unordered,
                            items: vec![IrListItem {
                                runs: vec![Run::text(mark.clone())],
                                children: Vec::new(),
                                child_list_kind: None,
                            }],
                        },
                        Block::PageBreak,
                    ],
                    label: None,
                    number: None,
                },
                Block::BibItem(BibEntry {
                    key: "k1".into(),
                    runs: vec![Run::text(mark)],
                }),
            ],
        };
        mark_appendix_headings(&mut doc);
        synthesize_heading_labels(&mut doc);
        split_where_explanations(&mut doc);
        merge_list_continuation_paragraphs(&mut doc);
        merge_adjacent_lists(&mut doc);
        normalize_list_punctuation(&mut doc);
        expand_cite_sentinels(&mut doc);

        // ParElem, ListItem, EnumItem, TermItem, LinkElem Label/Section, BoxElem, PadElem, BlockElem, StackElem, EquationElem, LrElem, AttachElem
        let seq = Content::sequence([
            ParbreakElem::new().pack(),
            ParElem::new(Content::empty()).pack(),
            ListItem::new(Content::empty()).pack(),
            EnumItem::new(Content::empty()).pack(),
            TermItem::new(TextElem::packed("Term"), TextElem::packed("Desc")).pack(),
            BoxElem::new().pack(),
            PadElem::new(TextElem::packed("Padded")).pack(),
            BlockElem::new().pack(),
            BlockElem::new()
                .with_body(Some(BlockBody::Content(TextElem::packed("InBlock"))))
                .pack(),
            StackElem::new(vec![
                StackChild::Spacing(Abs::pt(4.0).into()),
                StackChild::Block(TextElem::packed("InStack")),
            ])
            .pack(),
            LinkElem::new(
                LinkTarget::Label(Label::new(PicoStr::intern("lbl")).expect("label")),
                TextElem::packed("RefText"),
            )
            .pack(),
            LinkElem::new(
                LinkTarget::Dest(Destination::Location(typst::introspection::Location::new(
                    0,
                ))),
                TextElem::packed("LocText"),
            )
            .pack(),
            CiteElem::new(Label::new(PicoStr::intern("c1")).expect("label")).pack(),
            TextUnderlineElem::new(TextElem::packed("u")).pack(),
            SmartQuoteElem::new().with_double(false).pack(),
            RawElem::new(RawContent::Text("line1\nline2".into()))
                .with_block(true)
                .pack(),
            // Pending flush of space-only content
            typst_library::text::SpaceElem::shared().clone(),
            ParbreakElem::new().pack(),
        ]);
        let walked = walk_document(&seq);
        assert!(
            walked
                .blocks
                .iter()
                .any(|b| matches!(b, Block::List { .. }))
        );

        // find_table_in_content / has_structural_blocks / collect_image_blocks with wrappers
        let empty_box = BoxElem::new().pack();
        assert!(find_table_in_content(&empty_box).is_none());
        assert!(!has_structural_blocks(&empty_box));
        assert!(has_structural_blocks(&ParbreakElem::new().pack()));
        assert!(has_structural_blocks(
            &PadElem::new(PagebreakElem::new().pack()).pack()
        ));
        assert!(has_structural_blocks(
            &BoxElem::new()
                .with_body(Some(PagebreakElem::new().pack()))
                .pack()
        ));
        assert!(has_structural_blocks(
            &StackElem::new(vec![
                StackChild::Spacing(Abs::pt(2.0).into()),
                StackChild::Block(PagebreakElem::new().pack()),
            ])
            .pack()
        ));
        assert!(has_structural_blocks(
            &AlignElem::new(PagebreakElem::new().pack()).pack()
        ));
        assert!(
            find_table_in_content(&AlignElem::new(TableElem::new(Vec::new()).pack()).pack())
                .is_some()
        );
        assert!(
            find_table_in_content(
                &BlockElem::new()
                    .with_body(Some(BlockBody::Content(TableElem::new(Vec::new()).pack())))
                    .pack()
            )
            .is_some()
        );
        assert!(
            find_table_in_content(&Content::sequence([TableElem::new(Vec::new()).pack()]))
                .is_some()
        );

        let mut imgs = Vec::new();
        collect_image_blocks(
            &Content::sequence([
                LinkElem::new(
                    LinkTarget::Dest(Destination::Url(
                        typst_library::model::Url::new("https://example.com").expect("url"),
                    )),
                    PadElem::new(BoxElem::new().with_body(Some(empty_box.clone())).pack()).pack(),
                )
                .pack(),
                StackElem::new(vec![
                    StackChild::Spacing(Abs::pt(1.0).into()),
                    StackChild::Block(
                        BlockElem::new()
                            .with_body(Some(BlockBody::Content(Content::empty())))
                            .pack(),
                    ),
                ])
                .pack(),
                GridElem::new(vec![
                    GridChild::Item(GridItem::HLine(Packed::new(
                        typst_library::layout::GridHLine::new(),
                    ))),
                    GridChild::Item(GridItem::Cell(Packed::new(
                        typst_library::layout::GridCell::new(Content::empty()),
                    ))),
                ])
                .pack(),
            ]),
            &mut imgs,
        );
        assert!(imgs.is_empty());

        // Math AST edge cases: AttachElem with None/None, LrElem with [] and [only] and sequence, PrimesElem, classify_text branches
        let attach_none = AttachElem::new(TextElem::packed("x")).pack();
        assert!(matches!(convert_math(&attach_none), MathNode::Ident(ref s) if s == "x"));
        let lr_empty = LrElem::new(Content::empty()).pack();
        assert!(matches!(convert_math(&lr_empty), MathNode::Row(ref v) if v.is_empty()));
        let lr_only = LrElem::new(TextElem::packed("z")).pack();
        assert!(matches!(convert_math(&lr_only), MathNode::Ident(ref s) if s == "z"));
        let lr_seq = LrElem::new(Content::sequence([
            TextElem::packed("("),
            TextElem::packed("w"),
            TextElem::packed(")"),
        ]))
        .pack();
        assert!(matches!(convert_math(&lr_seq), MathNode::Delim { .. }));
        let primes = PrimesElem::new(2).pack();
        assert!(matches!(convert_math(&primes), MathNode::Sym(ref s) if s == "′′"));
        let space_and_text = Content::sequence([
            TextElem::packed("   "),
            TextElem::packed("1.5"),
            TextElem::packed("sin"),
            TextElem::packed("alpha"),
            TextElem::packed("foo bar1!"),
            typst_library::text::SpaceElem::shared().clone(),
        ]);
        let row_node = convert_math(&space_and_text);
        assert!(matches!(row_node, MathNode::Row(ref v) if v.len() >= 6));

        let _ = env_logger::builder()
            .is_test(true)
            .filter_level(log::LevelFilter::Trace)
            .try_init();

        // Explicit empty styles / 0em text size + StyledElem find_table_in_content
        let _ = explicit_text_size(&Styles::new());
        let mut style_map = Styles::new();
        style_map.set(
            TextElem::size,
            typst_library::text::TextSize(Abs::pt(0.0).into()),
        );
        assert_eq!(explicit_text_size(&style_map), None);
        let styled_table = StyledElem::new(TableElem::new(Vec::new()).pack(), Styles::new()).pack();
        assert!(find_table_in_content(&styled_table).is_some());

        // Trigger explicit_text_style italic + non-bold and StyledElem with empty body fallback
        let mut italic_style = Styles::new();
        italic_style.set(TextElem::style, FontStyle::Italic);
        let styled_text = StyledElem::new(TextElem::packed("i"), italic_style).pack();
        assert_eq!(runs_plain_text(&runs_from_inline(&styled_text)), "i");

        // Converter edge cases Wave 4 final sweep:
        // 1. DataSource::Path with and without extension (helpers.rs:114-116)
        let (p_ext, ext_png) = image_source_info(
            &DataSource::Path(typst_library::foundations::PathOrStr::Str(
                "assets/pic.png".into(),
            )),
            b"",
        );
        assert_eq!(p_ext, "assets/pic.png");
        assert_eq!(ext_png, "png");
        let rooted_pic = typst::syntax::RootedPath::new(
            typst::syntax::VirtualRoot::Project,
            typst::syntax::VirtualPath::new("assets/rooted.jpg").expect("rooted vpath"),
        );
        let (p_rooted, ext_jpg) = image_source_info(
            &DataSource::Path(typst_library::foundations::PathOrStr::Path(rooted_pic)),
            b"",
        );
        assert_eq!(p_rooted, "assets/rooted.jpg");
        assert_eq!(ext_jpg, "jpg");
        let (spath, sext) = image_source_info(
            &DataSource::Path(typst_library::foundations::PathOrStr::Str(
                "assets/noext".into(),
            )),
            b"\x89PNG\r\n\x1a\n",
        );
        assert_eq!(spath, "assets/noext");
        assert_eq!(sext, "png");

        // 2. inline.rs: BoxElem (empty & non-empty), PadElem, inline EquationElem, fallback plain_text (HighlightElem)
        let inline_edge = Content::sequence([
            BoxElem::new().pack(),
            BoxElem::new()
                .with_body(Some(TextElem::packed("boxed")))
                .pack(),
            PadElem::new(TextElem::packed("padded")).pack(),
            EquationElem::new(TextElem::packed("x"))
                .with_block(false)
                .pack(),
            typst_library::text::HighlightElem::new(TextElem::packed("hi")).pack(),
        ]);
        let inline_runs = runs_from_inline(&inline_edge);
        assert!(inline_runs.iter().any(|r| matches!(r, Run::InlineMath(_))));

        // 3. math.rs: nested SequenceElem in push_math, unrecognized math elem plain_text, empty TextElem, multi-char ident
        let math_seq = SequenceElem::new(vec![
            TextElem::packed(""),
            TextElem::packed("alphaBeta"),
            StrongElem::new(TextElem::packed("M")).pack(),
        ])
        .pack();
        let nested_math = convert_math(&EquationElem::new(math_seq.clone()).body);
        assert!(matches!(nested_math, MathNode::Row(_)));
        let mut inner_math = Vec::new();
        push_math(&math_seq, &mut inner_math);
        push_math(&ParbreakElem::new().pack(), &mut inner_math);
        assert!(!inner_math.is_empty());

        // 4. postprocess.rs: Figure caption:None, empty list continuation, empty last item continuation,
        //    empty "where:" legend part, trailing text after sentinel, labeled H2 inside chapter
        let tail_sentinel = format!(
            "{}k1{} tail",
            crate::prep::CITE_OPEN,
            crate::prep::CITE_CLOSE
        );
        let mut post_doc = Document {
            blocks: vec![
                Block::Heading {
                    level: 1,
                    runs: vec![Run::text("Глава 1")],
                    label: None,
                    numbered: true,
                },
                Block::Heading {
                    level: 2,
                    runs: vec![Run::text("Подраздел")],
                    label: Some("explicit_h2".into()),
                    numbered: true,
                },
                Block::Figure {
                    caption: None,
                    body: Vec::new(),
                    label: None,
                    number: None,
                },
                Block::List {
                    kind: ListKind::Unordered,
                    items: Vec::new(),
                },
                Block::Paragraph {
                    runs: vec![Run::text("after empty list")],
                    align: Align::Left,
                },
                Block::List {
                    kind: ListKind::Unordered,
                    items: vec![IrListItem {
                        runs: Vec::new(),
                        children: Vec::new(),
                        child_list_kind: None,
                    }],
                },
                Block::Paragraph {
                    runs: vec![Run::text("fills empty item")],
                    align: Align::Left,
                },
                Block::Paragraph {
                    runs: vec![
                        Run::text("где: a"),
                        Run::LineBreak,
                        Run::LineBreak,
                        Run::text(&tail_sentinel),
                    ],
                    align: Align::Left,
                },
            ],
        };
        synthesize_heading_labels(&mut post_doc);
        split_where_explanations(&mut post_doc);
        merge_list_continuation_paragraphs(&mut post_doc);
        expand_cite_sentinels(&mut post_doc);

        // 5. tables_images.rs: col_specs_from_sizing empty, block_contains_image Figure
        assert_eq!(col_specs_from_sizing(&[], 2).len(), 2);
        assert!(block_contains_image(&Block::Figure {
            caption: None,
            body: vec![Block::Image {
                source_path: "a.png".into(),
                alt: None,
                extension: "png".into(),
                bytes: Vec::new(),
            }],
            label: None,
            number: None,
        }));

        // 6. walk.rs + walk_helpers.rs: non-empty ParElem, EnumElem, TermsElem, 2-item Sequence find_table,
        //    has_structural_blocks (Equation block, BlockElem), build_list_item (multi-para, nested list, pagebreak)
        let nested_list_body = Content::sequence([
            TextElem::packed("para1"),
            ParbreakElem::new().pack(),
            TextElem::packed("para2"),
            ParbreakElem::new().pack(),
            ListElem::new(vec![Packed::new(ListItem::new(TextElem::packed("sub")))]).pack(),
            EnumElem::new(vec![Packed::new(EnumItem::new(TextElem::packed("sub2")))]).pack(),
            PagebreakElem::new().pack(),
        ]);
        let item_built = build_list_item(&nested_list_body);
        assert!(!item_built.children.is_empty());

        let walk_extra = Content::sequence([
            ParElem::new(TextElem::packed("explicit par elem")).pack(),
            EnumElem::new(vec![Packed::new(EnumItem::new(TextElem::packed("e1")))]).pack(),
            TermsElem::new(vec![Packed::new(TermItem::new(
                TextElem::packed("term"),
                TextElem::packed("desc"),
            ))])
            .pack(),
        ]);
        let walked_extra = walk_document(&walk_extra);
        assert!(walked_extra.blocks.len() >= 3);

        let two_seq_tbl =
            Content::sequence([TextElem::packed("x"), TableElem::new(Vec::new()).pack()]);
        assert!(find_table_in_content(&two_seq_tbl).is_some());
        assert!(has_structural_blocks(
            &EquationElem::new(TextElem::packed("x"))
                .with_block(true)
                .pack()
        ));
        assert!(has_structural_blocks(
            &StyledElem::new(PagebreakElem::new().pack(), Styles::new()).pack()
        ));
        assert!(has_structural_blocks(
            &BlockElem::new()
                .with_body(Some(BlockBody::Content(PagebreakElem::new().pack())))
                .pack()
        ));
        let mut empty_block_imgs = Vec::new();
        collect_image_blocks(&BlockElem::new().pack(), &mut empty_block_imgs);
        assert!(empty_block_imgs.is_empty());
    }

    #[test]
    fn full_typst_project_conversion_covers_all_converter_branches() {
        let _ = env_logger::builder()
            .is_test(true)
            .filter_level(log::LevelFilter::Trace)
            .try_init();
        let tmp = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            tmp.path().join("bad.svg"),
            b"<svg width=\"0\" height=\"0\"/>",
        )
        .expect("write bad svg");
        std::fs::write(
            tmp.path().join("good.svg"),
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12"><rect width="12" height="12" fill="red"/></svg>"#,
        )
        .expect("write good svg");
        let jpeg = b"\xff\xd8\xff\xe0\x00\x10JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00\xff\xd9";
        std::fs::write(tmp.path().join("ok.jpeg"), jpeg).expect("write jpeg");
        std::fs::write(
            tmp.path().join("main.typ"),
            r##"#set page(paper: "a4")
#set heading(numbering: "1.1")
#let bibitem(key, body) = []
#let src(key) = cite(label(key))

#outline(title: [Моё содержание], depth: 2)
#outline(title: none)
#outline(title: auto)

= Содержание
= Определения, обозначения и сокращения
= Введение
= Первый раздел <sec1>
== Подраздел без метки
#heading(level: 1, numbering: "1.1")[Явный #link("https://example.com")[линк] \ перенос]
#heading(level: 2, numbering: none)[Без номера]
= #text(size: 0pt)[z] #text(size: 14pt)[s] #text(size: 1em)[e] #text(weight: "bold")[b] #text(style: "italic")[i] #strong[st] #emph[em] #underline[u] #box()[] #box[b] #pad(1pt)[p] `raw` #link("https://example.com")[u] #link(<sec1>)[l] #link((page: 1, x: 0pt, y: 0pt))[pos] #ref(<sec1>) #cite(<k1>) $a + b$ #highlight[hi] 'a' "b"

Текст с #text(size: 1em)[em-размером], #text(style: "italic")[курсивом], 'одинарной', "двойной", `код` и #cite(<k1>) и #src("k1").
#text(size: 10pt)[$ x = y $ <styled_eq>]
См. @sec1 и #link("https://example.com")[сайт] и #box()[].
$ #text(fill: red)[m] + frac(a, b) + sqrt(x) + root(3, a+b) + x_1^2 + y_i + z^n + (a + b) + (()) + a'' + attach(x) + lim_(x -> 0) " " + alpha + sum + 1.5 + "alphaBeta" $
$ F = m a $ <eq_fma>
См. @eq_fma.

#line(length: 100%)
#pad(2pt)[Внутри #box[бокса].]

#table(
  columns: (50%, 60pt, 1fr),
  align: (right, center, left),
  table.header([A], [B], table.hline()),
  table.footer(table.hline(), [F1], [F2]),
  table.hline(),
  table.cell(colspan: 2)[M], [C],
  [1], [2], [3],
)

#table(
  columns: 2,
  align: (c, r) => center,
  [X], [Y], [Z],
)

#grid(
  columns: (1fr, 50pt),
  grid.header([GH1], [GH2], grid.hline()),
  grid.footer(grid.hline(), [GF1], [GF2]),
  grid.hline(),
  [G1], [G2], [G3],
)

#figure(
  grid(
    columns: 1,
    grid.header(image("ok.jpeg"), grid.hline()),
    grid.footer(grid.hline(), image("bad.svg")),
    block(image("good.svg", alt: "good")),
  ),
  caption: [Картинки внутри grid в figure],
) <fig_grid_imgs>

#figure(
  text(size: 8pt)[#align(center)[#box[#table(columns: 2, [T1], [T2], [T3], [T4])]]],
  caption: [Таблица в фигуре],
  kind: table,
) <fig_tbl>

#figure(
  table(columns: 2, [D1], [D2]),
  caption: [Прямая таблица в фигуре],
  kind: table,
) <fig_tbl_direct>

#figure([Просто текст без картинки], caption: [Текстовая фигура]) <fig_text_only>

#figure(image("ok.jpeg"), caption: [Прямая картинка в фигуре]) <fig_direct_img>

#figure(
  align(center)[#pad(1pt)[#box[#stack(
    spacing: 2pt,
    link("https://example.com", image("bad.svg", alt: "bad svg")),
    grid(
      columns: 1,
      grid.header([H]),
      grid.footer([F]),
      grid.hline(),
      image("ok.jpeg"),
    ),
  )]]],
  caption: [Комбинированная фигура],
) <fig_combo>

#image("bad.svg", alt: "standalone bad svg")
#image(bytes((0x47, 0x49, 0x46, 0x38, 0x39, 0x61)), format: "gif")
#image(bytes((0xff, 0xd8, 0xff, 0xe0)), format: "jpg")

/ Термин 1: Описание 1
/ Термин 2: Описание 2

1. Нумерованный пункт один
2. Нумерованный пункт два

где: $a$ — параметр один;\
$b$ — параметр два.

- Маркированный 1
  - Вложенный 1
- Маркированный 2

#list([Элемент списка без точки])
Продолжение открытого пункта списка.
#list([Второй список с точкой.])

#metadata((kind: "блок-схема", узлы: ((id: "n1", подпись: "Start", форма: "rect", колонка: 0, строка: 0), (id: "n2", подпись: "End", форма: "rect", колонка: 0, строка: 1)), связи: ((от: "n1", к: "n2"),)))
#metadata((other: 42))

#pagebreak()

= Приложения
== Дополнение А
== Дополнение Б
== Дополнение В
== Дополнение Г
== Дополнение Д
== Дополнение Е
== Дополнение Ж
== Дополнение И
== Дополнение К
== Дополнение Л
== Дополнение М
== Дополнение сверх лимита

= Заключение
= Список используемых источников

#bibitem("k1", [Acme Guide, 2026.])
"##,
        )
        .expect("write main.typ");

        let entry = tmp.path().join("main.typ");
        let artifacts = crate::compile(crate::CompileOptions {
            project_root: tmp.path().to_path_buf(),
            entry,
            reference_docx: None,
            engine: crate::DocxEngine::Manual,
            metadata: crate::DocMetadata::default(),
        })
        .expect("full typst project compile");
        assert!(!artifacts.docx.is_empty());
    }
}
