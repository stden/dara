//! IR -> `.docx` (ZIP + Office Open XML).
//!
//! Package layout:
//!   `[Content_Types].xml`
//!   `_rels/.rels`                          — root relationships
//!   `word/document.xml`                    — document body
//!   `word/_rels/document.xml.rels`         — styles / numbering / media / hyperlinks
//!   `word/styles.xml`                      — Heading 1..6, Caption, Equation, ...
//!   `word/numbering.xml`                   — bullet / decimal (3 levels)
//!   `word/media/*`                         — embedded images (PNG/JPG/SVG/GIF)
//!
//! The `m` namespace on `document.xml` is required for Word to render OMML math,
//! and language tag `ru-RU` is applied globally via docDefaults.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::io::Cursor;
use std::num::NonZeroU32;

use anyhow::Result;
use zip::write::{SimpleFileOptions, ZipWriter};

use crate::DocMetadata;
use crate::ir::{Align, Block, Document, ListItem, ListKind, Run, TableCell, TextStyle};
use crate::numbering::{NumberingState, ResolvedLabel};
use crate::toc::{TocEntry, collect_toc_entries};

// Prefixes w14/wp14 are required for `mc:Ignorable` so OpenXML validators accept them.
const DOC_XMLNS: &str = concat!(
    " xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"",
    " xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\"",
    " xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"",
    " xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\"",
    " xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"",
    " xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"",
    " xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\"",
    " xmlns:w14=\"http://schemas.microsoft.com/office/word/2010/wordml\"",
    " xmlns:wp14=\"http://schemas.microsoft.com/office/word/2010/wordprocessingDrawing\"",
    " mc:Ignorable=\"w14 wp14\"",
);

// A4 11906 twips minus margins: left 1701, right 567.
const TEXT_WIDTH_TWIPS: u32 = 9638;

/// Newtype over `NonZeroU32` for `bookmarkStart`/`bookmarkEnd` IDs. Word requires
/// ID >= 1; `NonZeroU32` prevents `BookmarkId(0)` and keeps `Option<BookmarkId>` at 4 bytes.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BookmarkId(NonZeroU32);

impl BookmarkId {
    /// First issued ID (Word counts from 1 rather than 0).
    const FIRST: Self = Self(NonZeroU32::MIN);

    /// Next ID, saturating at `u32::MAX` rather than panicking on overflow.
    fn next(self) -> Self {
        Self(self.0.checked_add(1).unwrap_or(NonZeroU32::MAX))
    }
}

impl std::fmt::Display for BookmarkId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// Newtype over `NonZeroU32` for image `<wp:docPr id="..">` / `<pic:cNvPr id="..">`.
/// Word requires unique IDs within drawings (separate from bookmarks) starting at 1.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DrawingId(NonZeroU32);

impl DrawingId {
    const FIRST: Self = Self(NonZeroU32::MIN);

    fn next(self) -> Self {
        Self(self.0.checked_add(1).unwrap_or(NonZeroU32::MAX))
    }
}

impl std::fmt::Display for DrawingId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}
const EMU_PER_TWIP: i64 = 635;
const IMAGE_MAX_WIDTH_EMU: i64 = TEXT_WIDTH_TWIPS as i64 * EMU_PER_TWIP;
const IMAGE_MAX_HEIGHT_EMU: i64 = 7_200_000;
const DEFAULT_IMAGE_WIDTH_EMU: i64 = 5_000_000;
const DEFAULT_IMAGE_HEIGHT_EMU: i64 = 4_000_000;

/// Resource accumulator for `word/_rels/document.xml.rels` and `word/media/`.
/// Always constructed via `Builder::new(...)` (`BookmarkId`/`DrawingId` have no `Default`).
struct Builder {
    /// Media entries: filename inside `word/media/` -> raw bytes.
    media: Vec<MediaEntry>,
    /// Deduplication map from source path or byte-hash token -> existing `rId`,
    /// avoiding duplicate media files when the same image appears multiple times.
    media_index: HashMap<String, String>,
    /// External hyperlinks: `rId` -> URL for `_rels`.
    hyperlinks: Vec<HyperlinkEntry>,
    /// Next relationship ID counter; starts at 10 so rId1..rId9 stay reserved
    /// for fixed package parts (styles, numbering, settings, headers/footers).
    next_rid: u32,
    /// Cross-reference label map (`label -> ResolvedLabel`).
    labels: HashMap<String, ResolvedLabel>,
    /// Bibliography key -> sequential source index `[N]`.
    cite_index: HashMap<String, u32>,
    /// Precomputed TOC entries (headings level 1..=3 + bookmark + number) so
    /// `write_toc` can populate pre-rendered lines immediately on document open.
    toc_entries: Vec<TocEntry>,
    /// Distinct newtype counters for bookmark IDs and drawing IDs.
    next_bookmark_id: BookmarkId,
    next_drawing_id: DrawingId,
    has_section_breaks: bool,
    /// Raw Typst label/key -> Word-compatible bookmark name.
    bookmark_names: HashMap<String, String>,
    used_bookmark_names: HashSet<String>,
    current_chapter: u32,
    current_section: u32,
    on_title_page: bool,
}

struct MediaEntry {
    rid: String,
    filename: String,
    bytes: Vec<u8>,
}

struct HyperlinkEntry {
    rid: String,
    url: String,
}

impl Builder {
    fn new(state: &NumberingState, toc_entries: Vec<TocEntry>) -> Self {
        Self {
            media: Vec::new(),
            media_index: HashMap::new(),
            hyperlinks: Vec::new(),
            next_rid: 10,
            labels: state.labels.clone(),
            cite_index: state.cite_index.clone(),
            toc_entries,
            next_bookmark_id: BookmarkId::FIRST,
            next_drawing_id: DrawingId::FIRST,
            has_section_breaks: false,
            bookmark_names: HashMap::new(),
            used_bookmark_names: HashSet::new(),
            current_chapter: 0,
            current_section: 0,
            on_title_page: true,
        }
    }

    fn alloc_rid(&mut self) -> String {
        let id = format!("rId{}", self.next_rid);
        self.next_rid += 1;
        id
    }

    /// Add an image asset, reusing any prior `word/media/` entry matching `source_path`
    /// (or content FNV-1a hash when `source_path` is empty / `"embedded-image"`).
    fn add_media(&mut self, source_path: &str, ext: &str, bytes: Vec<u8>) -> String {
        let key = if source_path.is_empty() || source_path == "embedded-image" {
            format!("hash:{:016x}", fnv1a64(&bytes))
        } else {
            format!("path:{source_path}")
        };
        if let Some(existing) = self.media_index.get(&key) {
            return existing.clone();
        }
        let index = self.media.len() + 1;
        let filename = format!("image{index}.{ext}");
        let rid = self.alloc_rid();
        self.media.push(MediaEntry {
            rid: rid.clone(),
            filename,
            bytes,
        });
        self.media_index.insert(key, rid.clone());
        rid
    }

    fn add_hyperlink(&mut self, url: &str) -> String {
        let rid = self.alloc_rid();
        self.hyperlinks.push(HyperlinkEntry {
            rid: rid.clone(),
            url: url.to_string(),
        });
        rid
    }

    fn next_bookmark(&mut self) -> BookmarkId {
        let id = self.next_bookmark_id;
        self.next_bookmark_id = self.next_bookmark_id.next();
        id
    }

    fn next_drawing(&mut self) -> DrawingId {
        let id = self.next_drawing_id;
        self.next_drawing_id = self.next_drawing_id.next();
        id
    }

    fn bookmark_for(&mut self, raw: &str) -> String {
        if let Some(name) = self.bookmark_names.get(raw) {
            return name.clone();
        }

        let base = word_bookmark_base(raw);
        let mut candidate = base.clone();
        let mut suffix = 2;
        while self.used_bookmark_names.contains(&candidate) {
            let suffix_text = format!("_{suffix}");
            let keep = 40usize.saturating_sub(suffix_text.len());
            candidate = format!("{}{}", truncate_chars(&base, keep), suffix_text);
            suffix += 1;
        }

        self.used_bookmark_names.insert(candidate.clone());
        self.bookmark_names
            .insert(raw.to_string(), candidate.clone());
        candidate
    }
}

include!("document_builder/build.rs");
include!("document_builder/blocks.rs");
include!("document_builder/toc.rs");
include!("document_builder/headings.rs");
include!("document_builder/tables_media.rs");
include!("document_builder/runs.rs");
include!("document_builder/package.rs");

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{Block, Run, TableCell};
    use std::io::Read;

    include!("document_builder/tests_helpers.rs");
    include!("document_builder/tests_core.rs");
    include!("document_builder/tests_tables.rs");
    include!("document_builder/tests_package.rs");
}
