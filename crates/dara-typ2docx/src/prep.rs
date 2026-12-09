//! Source-level препроцессор Typst-исходников.
//!
//! Решает две задачи, которые невозможно/громоздко решить через
//! `typst-eval`:
//!
//! 1. `#src(<src-key1>, <src-key2>, …)` — кастомная функция, которая в Typst-runtime
//!    возвращает строку `[1, 2]` через `context { … }`. На этапе eval
//!    `context` не разворачивается, поэтому мы не видим реальные номера.
//!    Решение: до запуска typst-eval заменяем все вызовы `#src(...)` на
//!    sentinel-токен, который выживает eval как обычный текст. После
//!    обхода Content в IR пост-проход в [`crate::converter`] разворачивает
//!    sentinel в `Run::CiteGroup`.
//!
//! 2. `#bibitem("key", [body])` — также кастомная функция; eval раскрывает
//!    её в блок с hanging-indent, но мы не можем надёжно отличить такой
//!    блок от обычного абзаца. Решение: вырезаем `#bibitem(...)` из
//!    исходника и собираем `(key, body)` в `Vec<RawBibItem>`. Билдер
//!    добавляет их в IR после walk_document как явные `Block::BibItem`.
//!
/// Маркеры, которые встраиваются в текст вместо `#src(...)`. Любая
/// последовательность ASCII-латиницы, не встречающаяся в нормальном
/// русском тексте ВКР, подходит — `zz…zz` совпадает с Python-вариантом.
pub const CITE_OPEN: &str = "zzCITEMARKzz";
pub const CITE_CLOSE: &str = "zzCITEENDzz";

/// Один пункт библиографии, извлечённый из исходника.
#[derive(Debug, Clone)]
pub struct RawBibItem {
    /// Ключ без префикса `src-` (так как Typst-метка `<src-fz-196>`
    /// отображается на ключ `fz-196`).
    pub key: String,
    /// Сырой Typst-текст body — будет вновь обёрнут в `#bibitem(...)`
    /// при добавлении в конец документа, но фактически разворачивается
    /// в свой `Block::BibItem` в IR.
    pub body: String,
}

/// Результат препроцессинга одного файла.
pub struct PreppedSource {
    pub text: String,
    pub bibitems: Vec<RawBibItem>,
}

/// Применить оба преобразования.
pub fn preprocess(source: &str) -> PreppedSource {
    let (text, bibitems) = extract_bibitems(source);
    let text = replace_citations(&text);
    PreppedSource { text, bibitems }
}

include!("prep/citations.rs");
include!("prep/bibliography.rs");
include!("prep/tests.rs");
