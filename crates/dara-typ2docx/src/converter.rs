//! typst → IR converter.
//!
//! Разделён на две фазы:
//! 1. [`compile_project`]: запускает `typst_eval::eval` на главном Source,
//!    возвращает Content-дерево (pre-layout) и layout-карту страниц
//!    (через `typst::compile`).
//! 2. [`walk_document`]: рекурсивно обходит Content и строит [`Document`].

use anyhow::Result;
use comemo::Track;
use log::debug;
use std::collections::HashMap;
use typst::World;
use typst::diag::{SourceDiagnostic, Warned};
use typst::engine::{Route, Sink, Traced};
use typst::foundations::{Content, SequenceElem, StyleChain, StyledElem, Styles};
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

/// Продукт первой фазы.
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
        &typst::ROUTINES,
        world_tracked,
        traced.track(),
        sink.track_mut(),
        route.track(),
        &main_source,
    )
    .map_err(|errors| format_errors("typst-eval", errors))?;

    let content = module.content();
    debug!("получено Content из typst-eval");

    // ── Warnings ────────────────────────────────────────────────────────
    let warnings = sink.warnings().iter().map(format_diag).collect::<Vec<_>>();

    // ── typst::compile → layout-карта PAGEREF ───────────────────────────
    // layout-карта `label → номер страницы` нужна TOC-эмиттеру, чтобы
    // PAGEREF-поля выходили с настоящими номерами вместо cached "1" (иначе
    // build.sh приходится дёргать LibreOffice `update_fields()` ~8 с).
    // Стоимость самого typst::compile — 50-200 мс.
    let mut layout: Option<LayoutInfo> = None;
    let Warned {
        output,
        warnings: _,
    } = typst::compile::<typst::layout::PagedDocument>(world);
    match output {
        Ok(paged) => layout = Some(extract_layout_info(&paged)),
        Err(errors) => log::warn!(
            "typst::compile не сформировал PagedDocument: {}",
            format_errors("typst-compile", errors)
        ),
    }

    Ok(CompiledProject {
        content,
        layout,
        warnings,
    })
}

/// Извлекает `label → номер страницы` из `Introspector` готового
/// `PagedDocument`. Локатабельные элементы с `<label>` (heading'и,
/// figure'ы, equation'ы) попадают в карту; не-меченые игнорируются —
/// TOC-эмиттер использует `label_to_page.get(...)` с fallback на "1".
fn extract_layout_info(doc: &typst::layout::PagedDocument) -> LayoutInfo {
    let mut map: HashMap<String, u32> = HashMap::new();
    let introspector = &doc.introspector;
    let mut total_elems = 0u32;
    let mut elems_with_label = 0u32;
    for elem in introspector.all() {
        total_elems += 1;
        let Some(loc) = elem.location() else {
            continue;
        };
        let Some(label) = elem.label() else {
            continue;
        };
        elems_with_label += 1;
        let page: usize = introspector.page(loc).into();
        map.entry(label.resolve().to_string())
            .or_insert(page as u32);
    }
    log::info!(
        "[layout] introspector: {total_elems} elems, {elems_with_label} with label, {} unique labels mapped, {} pages",
        map.len(),
        doc.pages.len()
    );
    if std::env::var_os("TYP2DOCX_DEBUG_LAYOUT").is_some() {
        for (label, page) in &map {
            eprintln!("[layout-debug] {label} → page {page}");
        }
    }
    LayoutInfo {
        label_to_page: map,
        total_pages: doc.pages.len() as u32,
    }
}

/// Форматирование ошибок Typst в единое сообщение anyhow.
fn format_errors<I>(phase: &str, errors: I) -> anyhow::Error
where
    I: IntoIterator<Item = SourceDiagnostic>,
{
    let mut out = format!("{}: ошибки Typst:\n", phase);
    for (i, d) in errors.into_iter().enumerate() {
        out.push_str(&format!("  {}. {}\n", i + 1, d.message));
        for h in &d.hints {
            out.push_str(&format!("     подсказка: {h}\n"));
        }
    }
    anyhow::anyhow!(out)
}

fn format_diag(d: &SourceDiagnostic) -> String {
    d.message.to_string()
}

// ─── Вторая фаза: Content → IR ───────────────────────────────────────────

include!("converter/postprocess.rs");
include!("converter/walk.rs");
include!("converter/walk_helpers.rs");
include!("converter/helpers.rs");
include!("converter/inline.rs");
include!("converter/tables_images.rs");
include!("converter/math.rs");
include!("converter/bibliography.rs");
