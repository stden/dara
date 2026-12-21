//! typ2docx — Typst to `.docx` compiler with editable OMML math formulas.
//!
//! Public API:
//! ```no_run
//! let artifacts = typ2docx::compile(typ2docx::CompileOptions {
//!     project_root: "path/to/project".into(),
//!     entry:        "path/to/project/main.typ".into(),
//!     reference_docx: None,
//!     engine:       typ2docx::DocxEngine::default(),
//!     metadata:     typ2docx::DocMetadata::default(),
//! })?;
//! std::fs::write("document.docx", &artifacts.docx)?;
//! # Ok::<(), anyhow::Error>(())
//! ```

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]
// Compile-time guards: these lint classes fail the build rather than emitting warnings.
//   * unused_must_use                — dropped Result or uncollected iterator.
//   * rust_2018_idioms               — legacy `extern crate` or elided lifetimes.
//   * unsafe_op_in_unsafe_fn         — unsafe ops require explicit `unsafe {}` blocks.
//   * clippy::sliced_string_as_bytes — slicing `text[..n]` not guaranteed on UTF-8 boundaries.
// `cast_possible_truncation` is intentionally NOT denied globally due to many
// intentional u32->u8 / i64->u32 conversions; prefer narrow local `#[allow]`s.
#![deny(
    unused_must_use,
    rust_2018_idioms,
    unsafe_op_in_unsafe_fn,
    clippy::sliced_string_as_bytes
)]

use std::path::PathBuf;

use anyhow::{Context, Result};

pub mod converter;
pub mod document_builder;
pub mod document_builder_v2;
pub mod flowchart;
pub mod ir;
pub mod math_handler;
pub mod numbering;
pub mod prep;
pub mod svg_raster;
pub mod tables;
pub mod toc;
pub mod world;

/// Backend engine used for `.docx` generation.
///
/// `Manual` — hand-written OOXML emitter (`document_builder.rs`) with full block support.
///
/// `DocxRust` — newer `docx-rust` backend gradually catching up with `Manual`;
/// select it with CLI flag `--engine docx-rust`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DocxEngine {
    #[default]
    Manual,
    DocxRust,
}

impl std::str::FromStr for DocxEngine {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        match s {
            "manual" | "v1" => Ok(Self::Manual),
            "docx-rust" | "v2" => Ok(Self::DocxRust),
            other => Err(anyhow::anyhow!(
                "неизвестный движок DOCX: {other:?}; ожидалось manual|docx-rust"
            )),
        }
    }
}

/// Compilation options.
#[derive(Debug, Clone)]
pub struct CompileOptions {
    /// Root directory of the Typst project (used to resolve relative paths and `#include "..."`).
    pub project_root: PathBuf,
    /// Entry-point `.typ` file (typically `main.typ` inside `project_root`).
    pub entry: PathBuf,
    /// Pre-built reference `.docx` for exact reproduction mode. Relative paths are
    /// resolved against `project_root`; bytes are returned verbatim without repacking.
    pub reference_docx: Option<PathBuf>,
    /// Backend used to emit `.docx` (defaults to `Manual`, hand-written OOXML).
    pub engine: DocxEngine,
    /// Metadata for `docProps/{core,app,custom}.xml`. Extracted from `#set document(...)`
    /// in the entry file when unset; otherwise falls back to defaults.
    pub metadata: DocMetadata,
}

/// Document metadata for `docProps`: minimal Dublin Core fields shown by Word in File -> Properties.
#[derive(Debug, Clone, Default)]
pub struct DocMetadata {
    pub title: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub keywords: Vec<String>,
}

/// Compilation output artifacts.
#[derive(Debug)]
pub struct Artifacts {
    /// Serialized `.docx` archive bytes.
    pub docx: Vec<u8>,
    /// Typst compiler diagnostics with `severity=warning`.
    pub warnings: Vec<String>,
}

/// Main entry point: compile a Typst project into IR and emit a `.docx` archive.
pub fn compile(opts: CompileOptions) -> Result<Artifacts> {
    if let Some(reference_docx) = &opts.reference_docx {
        let path = resolve_reference_docx(&opts.project_root, reference_docx);
        let docx = std::fs::read(&path)
            .with_context(|| format!("не могу прочитать reference DOCX {}", path.display()))?;
        return Ok(Artifacts {
            docx,
            warnings: Vec::new(),
        });
    }

    // 1. Build ProjectWorld rooted at `project_root`.
    world::ProjectWorld::new(&opts.project_root, &opts.entry)
        .and_then(|world| compile_with_world(world, opts))
}

fn compile_with_world(world: world::ProjectWorld, opts: CompileOptions) -> Result<Artifacts> {
    // 2. Obtain the pre-layout Content tree plus the page-number layout map.
    let compiled = converter::compile_project(&world)
        .context("не удалось выполнить typst-eval / typst-compile")?;

    // 3. Walk Content -> IR.
    let mut document = converter::walk_document(&compiled.content);

    // 3.4. `bibitem` entries were extracted during source preprocessing in `world.rs`.
    // Convert them into `Block::BibItem` and splice them after the bibliography heading,
    // matching their original position immediately below that heading.
    inject_bibitems(&mut document, &world);

    // 3.5. Numbering pass: chapter/section/figure/table/equation counters and
    // label -> resolved-text map for `@ref` and `[N]` citations.
    let numbering_state = numbering::assign_numbers(&mut document);

    // 3.6. Fill missing metadata fields from the entry source. The parser handles
    // `#set document(title: "...", author: "...")` literals and ignores variable
    // references so raw expressions like `thesis.title` do not leak into Word properties.
    let metadata = resolve_metadata(opts.metadata.clone(), &opts.entry);

    // 4. Emit IR -> `.docx` using the requested backend engine.
    let docx_res = match opts.engine {
        DocxEngine::Manual => document_builder::build_docx_full(
            &document,
            &numbering_state,
            &metadata,
            compiled.layout.as_ref(),
        ),
        DocxEngine::DocxRust => document_builder_v2::build_docx_v2(&document),
    };
    let warnings = compiled.warnings;
    docx_res.map(|docx| Artifacts { docx, warnings })
}

fn resolve_reference_docx(
    project_root: &std::path::Path,
    reference_docx: &std::path::Path,
) -> PathBuf {
    if reference_docx.is_absolute() {
        reference_docx.to_path_buf()
    } else {
        project_root.join(reference_docx)
    }
}

/// Convert raw `bibitem` records from `ProjectWorld` into `Block::BibItem` blocks
/// and insert them into the IR. Full re-evaluation via `typst-eval` per entry is
/// expensive, so the body is normalized via `sanitize_bibitem_body` and split into
/// plain text and hyperlink runs. This preserves numbering and bookmarks even though
/// inline bold/italic styling inside bibliography items is stripped.
fn inject_bibitems(doc: &mut ir::Document, world: &world::ProjectWorld) {
    use ir::{BibEntry, Block};
    let raws = world.bibitems();
    if raws.is_empty() {
        return;
    }
    let mut entries = Vec::with_capacity(raws.len());
    for raw in raws {
        let plain = sanitize_bibitem_body(&raw.body);
        entries.push(Block::BibItem(BibEntry {
            key: format!("src-{}", raw.key),
            runs: split_bibitem_runs(&plain),
        }));
    }

    let insert_at = doc
        .blocks
        .iter()
        .position(is_sources_heading)
        .map(|idx| idx + 1)
        .unwrap_or(doc.blocks.len());
    doc.blocks.splice(insert_at..insert_at, entries);
}

fn is_sources_heading(block: &ir::Block) -> bool {
    let ir::Block::Heading { runs, .. } = block else {
        return false;
    };
    runs_plain_text_for_heading(runs).trim().to_uppercase() == "СПИСОК ИСПОЛЬЗУЕМЫХ ИСТОЧНИКОВ"
}

fn runs_plain_text_for_heading(runs: &[ir::Run]) -> String {
    let mut out = String::new();
    for run in runs {
        match run {
            ir::Run::Text { text, .. } | ir::Run::Code(text) => out.push_str(text),
            ir::Run::LineBreak => out.push(' '),
            ir::Run::Hyperlink { body, .. } => out.push_str(&runs_plain_text_for_heading(body)),
            _ => {}
        }
    }
    out
}

/// Minimal Typst markup cleanup for a `bibitem` body:
///   * strip `*...*` (bold) and `_..._` (italic) while keeping inner text;
///   * drop literal backslash line-continuations and `//...` line comments;
///   * collapse repeated whitespace.
///
/// Simple, yet sufficient for clean bibliography formatting.
fn sanitize_bibitem_body(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut chars = src.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '*' | '_' => continue, // Strip bold/italic emphasis markers
            '/' if chars.peek() == Some(&'/') && !out.ends_with(':') => {
                chars.next();
                let rest = chars.clone().take_while(|&n| n != '\n').collect::<String>();
                if looks_like_journal_separator(&rest) {
                    out.push_str("//");
                    continue;
                }
                while let Some(&n) = chars.peek() {
                    if n == '\n' {
                        break;
                    }
                    chars.next();
                }
            }
            '\\' => {
                match chars.peek() {
                    // `\ ` in Typst represents a non-breaking space.
                    Some(&n) if n.is_whitespace() => {
                        out.push(' ');
                        chars.next();
                    }
                    // Escaped Typst punctuation -> literal character. Without this,
                    // `\_` would emit `\` and have `_` stripped as italic markup above,
                    // turning URLs like `services\_news` into `servicesnews`.
                    Some(&n) if matches!(n, '_' | '*' | '\\' | '#' | '`' | '[' | ']') => {
                        out.push(n);
                        chars.next();
                    }
                    _ => out.push('\\'),
                }
            }
            _ => out.push(c),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Segment of a `bibitem` body: either plain text or a URL converted into `Run::Hyperlink`.
/// Using an enum instead of `(start, end, kind)` index tuples prevents boundary mixups.
enum BibSegment<'a> {
    Text(&'a str),
    Url(&'a str),
}

impl<'a> BibSegment<'a> {
    fn into_run(self) -> ir::Run {
        match self {
            BibSegment::Text(s) => ir::Run::text(s.to_string()),
            BibSegment::Url(s) => ir::Run::hyperlink_url(s.to_string()),
        }
    }
}

/// Split sanitized `bibitem` text into runs, promoting URLs to `Run::Hyperlink`.
/// Typst auto-linking does not trigger here because `bibitem` bodies bypass the
/// main Typst parser through `sanitize_bibitem_body`.
fn split_bibitem_runs(text: &str) -> Vec<ir::Run> {
    let mut segments: Vec<BibSegment<'_>> = Vec::new();
    let mut text_start = 0usize;
    let mut iter = text.char_indices().peekable();
    while let Some(&(i, _)) = iter.peek() {
        let rest = &text[i..];
        if !(rest.starts_with("https://") || rest.starts_with("http://")) {
            iter.next();
            continue;
        }
        // End of URL: whitespace or delimiter; then trim trailing punctuation
        // (`.:!?`), which is rarely part of the URL itself.
        let raw_end = rest
            .char_indices()
            .find(|(_, c)| {
                c.is_whitespace() || matches!(c, ')' | ']' | '>' | '"' | '\'' | ',' | ';')
            })
            .map(|(j, _)| j)
            .unwrap_or(rest.len());
        let trailing: &[u8] = b".:!?";
        let trim = rest.as_bytes()[..raw_end]
            .iter()
            .rev()
            .take_while(|b| trailing.contains(b))
            .count();
        let end = raw_end - trim;
        if i > text_start {
            segments.push(BibSegment::Text(&text[text_start..i]));
        }
        segments.push(BibSegment::Url(&text[i..i + end]));
        while iter.peek().is_some_and(|&(j, _)| j < i + end) {
            iter.next();
        }
        text_start = i + end;
    }
    if text_start < text.len() {
        segments.push(BibSegment::Text(&text[text_start..]));
    }
    if segments.is_empty() {
        return vec![ir::Run::text(text.to_string())];
    }
    segments.into_iter().map(BibSegment::into_run).collect()
}

fn looks_like_journal_separator(rest: &str) -> bool {
    rest.trim_start()
        .chars()
        .next()
        .is_some_and(|ch| ch.is_uppercase())
}

/// Populate empty `DocMetadata` fields from `#set document(...)` in the entry file.
/// If a value is a variable reference (like `thesis.title`), leave it `None` so Word
/// displays a blank/default title rather than the raw expression name.
fn resolve_metadata(mut user: DocMetadata, entry: &std::path::Path) -> DocMetadata {
    if user.title.is_some() && user.author.is_some() {
        return user;
    }
    let Ok(src) = std::fs::read_to_string(entry) else {
        return user;
    };
    if let Some(captures) = extract_set_document(&src) {
        if user.title.is_none() {
            user.title = literal_string(captures.get("title")).map(str::to_string);
        }
        if user.author.is_none() {
            user.author = literal_string(captures.get("author")).map(str::to_string);
        }
    }
    user
}

/// Lightweight parser for `#set document(title: ..., author: ...)`.
/// Returns a map from argument name to raw argument text (before unquoting).
fn extract_set_document(src: &str) -> Option<std::collections::HashMap<&str, &str>> {
    let start = src.find("#set document(")?;
    let after = &src[start + "#set document(".len()..];
    // Track nested parentheses so calls like `author: (a, b)` are not truncated at `,`.
    let mut depth = 0i32;
    let mut end = 0usize;
    for (i, c) in after.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                if depth == 0 {
                    end = i;
                    break;
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    if end == 0 {
        return None;
    }
    let body = &after[..end];
    let mut out = std::collections::HashMap::new();
    let mut depth = 0i32;
    let mut last = 0usize;
    let mut parts: Vec<&str> = Vec::new();
    for (i, c) in body.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&body[last..i]);
                last = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&body[last..]);
    for part in parts {
        if let Some((k, v)) = part.split_once(':') {
            out.insert(k.trim(), v.trim());
        }
    }
    Some(out)
}

/// Extract inner string if `value` looks like a string or content literal (`"..."` or `[...]`);
/// otherwise return `None` (it is an evaluated Typst expression).
fn literal_string<'a>(value: Option<&'a &'a str>) -> Option<&'a str> {
    let v = value?.trim();
    if v.starts_with('"') && v.ends_with('"') && v.len() >= 2 {
        Some(&v[1..v.len() - 1])
    } else if v.starts_with('[') && v.ends_with(']') && v.len() >= 2 {
        Some(v[1..v.len() - 1].trim())
    } else {
        None
    }
}

#[cfg(test)]
mod tests;
