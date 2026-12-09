//! IR → .docx (ZIP + Office Open XML).
//!
//! Структура пакета:
//!   `[Content_Types].xml`
//!   _rels/.rels                            — корень relationships
//!   word/document.xml                      — содержимое
//!   word/_rels/document.xml.rels           — styles / numbering / media / hyperlinks
//!   word/styles.xml                        — Heading 1..6, Caption, Equation, …
//!   word/numbering.xml                     — bullet / decimal (3 уровня)
//!   word/media/*                           — изображения (PNG/JPG/SVG/GIF)
//!
//! Namespace `m` обязателен в корне document.xml — без него Word не рендерит
//! OMML. Language tag `ru-RU` подставляется глобально через docDefaults.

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

// Префиксы w14/wp14 нужны для mc:Ignorable; без объявления xmlns
// OpenXmlValidator выбрасывает MC_InvalidIgnorableAttribute (см. .NET-линтер).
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

// A4 11906 twips minus MIIT margins: left 1701, right 567.
const TEXT_WIDTH_TWIPS: u32 = 9638;

/// Newtype над `NonZeroU32` для id `bookmarkStart/bookmarkEnd`. Word
/// требует id ≥ 1; с `NonZeroU32` невалидное значение `BookmarkId(0)`
/// невозможно сконструировать без `unsafe`. Бонус: `Option<BookmarkId>`
/// занимает 4 байта, не 8 (niche-оптимизация).
/// `repr(transparent)` гарантирует тот же ABI и размер, что у u32.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BookmarkId(NonZeroU32);

impl BookmarkId {
    /// Первый выдаваемый id. Word считает с 1, а не с 0.
    const FIRST: Self = Self(NonZeroU32::MIN);

    /// Следующий id. На переполнении (`u32::MAX` ≈ 4 млрд закладок —
    /// нереально в одном docx) насыщаемся в MAX, не паникуем.
    fn next(self) -> Self {
        Self(self.0.checked_add(1).unwrap_or(NonZeroU32::MAX))
    }
}

impl std::fmt::Display for BookmarkId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// Newtype над `NonZeroU32` для `<wp:docPr id="..">` / `<pic:cNvPr id="..">`
/// картинок. Семантически отдельный счётчик: Word требует уникальность
/// внутри одного «слоя» (drawing), но разрешает пересечения c bookmark-id.
/// `NonZeroU32` исключает id=0 (Word считает с 1).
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

/// Накопитель ресурсов: изображения и hyperlinks превращаются в записи
/// `word/_rels/document.xml.rels` + файлы в `word/media/`.
/// `Default` намеренно не дерится: `BookmarkId`/`DrawingId` поверх
/// `NonZeroU32` не имеют Default, а `Builder::default()` нигде не
/// вызывается — все конструкторы идут через `Builder::new(...)`.
struct Builder {
    /// Картинки: имя файла в word/media/ (без префикса) → байты.
    media: Vec<MediaEntry>,
    /// Дедупликация: ключ источника (source_path или sha-подобный токен)
    /// → rId уже добавленной картинки. Без неё каждый `image("foo.png")`
    /// клал бы файл в архив повторно — Word/LO их не объединяют, а размер
    /// .docx раздувается кратно числу повторов.
    media_index: HashMap<String, String>,
    /// Внешние гиперссылки: rId → URL (для записи в _rels).
    hyperlinks: Vec<HyperlinkEntry>,
    /// Счётчик уникальных rId. Стартует с 10, чтобы зарезервировать
    /// rId1..rId9 под фиксированные части (styles, numbering, settings,
    /// footer и т.д.).
    next_rid: u32,
    /// Карта меток (label → resolved info).
    labels: HashMap<String, ResolvedLabel>,
    /// Карта ключей библиографии: bib_key → номер источника [N].
    cite_index: HashMap<String, u32>,
    /// Готовые TOC-записи (заголовки 1..3 уровня + bookmark + номер).
    /// Передаются заранее, чтобы `write_toc` мог развернуть TOC-поле в
    /// уже наполненные строки оглавления — иначе Word при открытии
    /// показывает диалог «document contains fields that may refer to
    /// other files» (TOC \o с пустым телом + принудительное обновление полей).
    toc_entries: Vec<TocEntry>,
    /// Уникальные id для bookmark’ов и docPr картинок. Newtype'ы (а не
    /// «голый» u32) исключают перепутывание: компилятор не даст передать
    /// `DrawingId` туда, где ожидается `BookmarkId`, и наоборот. По
    /// памяти/коду — то же u32 (`#[repr(transparent)]`).
    next_bookmark_id: BookmarkId,
    next_drawing_id: DrawingId,
    has_section_breaks: bool,
    /// Raw Typst label/key → Word-compatible bookmark name.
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

    /// Добавить картинку, переиспользуя файл из `word/media/`, если он уже
    /// был положен с таким же `source_path`. `source_path` пустой или
    /// "embedded-image" → используем хэш байтов как ключ, иначе одна и та
    /// же inline-картинка (без пути) попадёт в архив несколько раз.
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
