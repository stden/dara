//! typ2docx — Typst → .docx с настоящими OMML-формулами.
//!
//! Публичный API:
//! ```no_run
//! let artifacts = typ2docx::compile(typ2docx::CompileOptions {
//!     project_root: "path/to/project".into(),
//!     entry:        "path/to/project/VKR.typ".into(),
//!     reference_docx: None,
//!     engine:       typ2docx::DocxEngine::default(),
//!     metadata:     typ2docx::DocMetadata::default(),
//! })?;
//! std::fs::write("VKR.docx", &artifacts.docx)?;
//! # Ok::<(), anyhow::Error>(())
//! ```

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]
// Compile-time щиты: эти классы ошибок — ошибка сборки, не warning.
//   * unused_must_use            — потерянный Result/итератор без .collect().
//   * rust_2018_idioms           — старые `extern crate`, неявные lifetimes.
//   * unsafe_op_in_unsafe_fn     — unsafe-операция требует явного `unsafe {}`.
//   * clippy::sliced_string_as_bytes — срез `text[..n]` не на границе UTF-8.
// `cast_possible_truncation` НЕ деним: десятки легитимных u32→u8/i64→u32;
// предпочитаем узкий локальный `#[allow]` глобальному deny с шумом.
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

/// Какой бэкенд использовать для генерации .docx.
///
/// `Manual` — текущий ручной эмиттер (`document_builder.rs`),
/// проверенный нормоконтролем 5-07 и .NET-линтером.
///
/// `DocxRust` — новый путь через крейт `docx-rust`. Постепенно догоняет
/// функциональность Manual; пока поддерживает не все блоки. Чтобы
/// переключиться, используется флаг CLI `--engine docx-rust`.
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

/// Аргументы компиляции.
#[derive(Debug, Clone)]
pub struct CompileOptions {
    /// Корневой каталог проекта Typst (для разрешения относительных путей и
    /// `#include "..."`).
    pub project_root: PathBuf,
    /// Файл-точка входа (обычно `VKR.typ` внутри project_root).
    pub entry: PathBuf,
    /// Готовый DOCX-эталон для режима точного воспроизведения. Относительный
    /// путь разрешается от `project_root`; байты возвращаются без перепаковки.
    pub reference_docx: Option<PathBuf>,
    /// Какой бэкенд эмитить .docx (по умолчанию — `Manual`, ручной XML).
    pub engine: DocxEngine,
    /// Метаданные для `docProps/{core,app,custom}.xml`. Если не заданы —
    /// извлекаются из `#set document(...)` в entry-файле; если и оттуда
    /// не получилось — берутся дефолты (`title="ВКР"`, `author=""`).
    pub metadata: DocMetadata,
}

/// Метаданные документа для docProps. Минимальный набор Dublin Core,
/// который Word показывает в File → Properties.
#[derive(Debug, Clone, Default)]
pub struct DocMetadata {
    pub title: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub keywords: Vec<String>,
}

/// Результаты компиляции.
#[derive(Debug)]
pub struct Artifacts {
    /// Содержимое готового .docx.
    pub docx: Vec<u8>,
    /// Предупреждения typst (сорс-диагностики severity=warning).
    pub warnings: Vec<String>,
}

/// Главная точка входа: скомпилировать Typst-проект в IR и оформить в .docx.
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

    // 1. Строим World, указывающий на корень проекта.
    let world = world::ProjectWorld::new(&opts.project_root, &opts.entry)
        .with_context(|| format!("инициализация World для {}", opts.entry.display()))?;

    // 2. Получаем Content-дерево (pre-layout) + layout-карту страниц.
    let compiled = converter::compile_project(&world)
        .context("не удалось выполнить typst-eval / typst-compile")?;

    // 3. Обходим Content → IR.
    let mut document = converter::walk_document(&compiled.content);

    // 3.4. Bibitem'ы извлечены препроцессингом исходников в `world.rs`.
    // Превращаем их в `Block::BibItem` и докидываем в конец документа.
    // На стадии вёрстки секция «СПИСОК ИСПОЛЬЗУЕМЫХ ИСТОЧНИКОВ» уже
    // присутствует как обычный заголовок; bibitem'ы пристёгиваются
    // следом, потому что в исходнике они шли сразу за этим заголовком.
    inject_bibitems(&mut document, &world);

    // 3.5. Проход нумерации: счётчики глав/§/рисунков/таблиц/формул и
    // карта меток label → resolved-text для @ref / [N].
    let numbering_state = numbering::assign_numbers(&mut document);

    // 3.6. Заполняем недостающие поля метаданных из исходника. Регулярка
    // справляется с типичной формой `#set document(title: "...", author: "...")`
    // и с обращением к переменной (тогда возвращается имя переменной — лучше
    // ничего, чем подставлять «thesis.title» в свойства файла).
    let metadata = resolve_metadata(opts.metadata.clone(), &opts.entry);

    // 4. IR → .docx (выбираем эмиттер по запрошенному бэкенду).
    let docx = match opts.engine {
        DocxEngine::Manual => document_builder::build_docx_full(
            &document,
            &numbering_state,
            &metadata,
            compiled.layout.as_ref(),
        )
        .context("ошибка записи OOXML/ZIP (manual)")?,
        DocxEngine::DocxRust => document_builder_v2::build_docx_v2(&document)
            .context("ошибка записи OOXML/ZIP (docx-rust)")?,
    };

    Ok(Artifacts {
        docx,
        warnings: compiled.warnings,
    })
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

/// Конвертировать сырые bibitem-записи из World в `Block::BibItem`-блоки и
/// добавить их в IR. Сырое body — это Typst-разметка строки источника
/// (вида `Alice A. *Statistics*. Acme Press, 2020.`); парсить её
/// заново через typst-eval ради одного абзаца дорого, поэтому пока
/// упрощаем: складываем body как один Run::Text, выкинув очевидные
/// разметочные символы. Это даёт правильный список с номерами и
/// закладками, хотя курсив/жирность внутри пункта может пропасть.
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

/// Минимальная очистка Typst-разметки body bibitem'а:
///   * убираем `*…*` (жирность) и `_…_` (курсив) сохраняя содержимое;
///   * убираем литеральные backslash-переносы и комментарии `//…`;
///   * схлопываем повторные пробелы.
///
/// Не идеально, но достаточно для корректного вида списка источников.
fn sanitize_bibitem_body(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut chars = src.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '*' | '_' => continue, // курсив/жирность — выкидываем разметку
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
                    // `\ ` в Typst = неразрывный пробел.
                    Some(&n) if n.is_whitespace() => {
                        out.push(' ');
                        chars.next();
                    }
                    // Экранированные служебные символы Typst → литерал.
                    // Без этого `\_` давал `\` + снятый ниже как разметка `_`,
                    // и URL `services\_news` рендерился как `servicesnews`.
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

/// Сегмент тела bibitem'а: либо обычный текст, либо URL, который ушёл бы
/// в `Run::Hyperlink`. Enum-результат вместо `(start, end, kind)`-кортежей
/// исключает перепутывание границ при сборке runs
/// (правило `feedback_rust_enum_maximalism`).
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

/// Разбивает очищенный текст bibitem'а на последовательность runs,
/// выделяя URL'ы в `Run::Hyperlink`. Typst auto-link не срабатывает,
/// потому что тело bibitem обходится через `sanitize_bibitem_body`
/// помимо Typst-парсера. Здесь повторяем минимальную URL-логику.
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
        // Конец URL: пробел или граничный знак; затем срезаем хвостовые
        // пунктуационные символы (`.:!?`), которые почти никогда не часть URL.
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

/// Заполнить пустые поля `DocMetadata` значениями из `#set document(...)` в
/// entry-файле. Если значение — переменная (вида `thesis.title`),
/// оставляем None: пусть лучше Word покажет «Untitled», чем сырое имя
/// Typst-выражения.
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

/// Жирный, но прагматичный парсер `#set document(title: ..., author: ...)`.
/// Возвращает HashMap имя → текст-аргумента (без кавычек, как пришло).
fn extract_set_document(src: &str) -> Option<std::collections::HashMap<&str, &str>> {
    let start = src.find("#set document(")?;
    let after = &src[start + "#set document(".len()..];
    // Идём по символам, считаем уровни вложенности скобок — нужно, чтобы
    // вызовы вида `author: (a, b)` не обрезались на первой запятой.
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

/// Если значение похоже на строковый литерал (`"..."` или `[...]`) —
/// извлечь содержимое; иначе вернуть None (это Typst-выражение).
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
