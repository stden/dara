//! Source-level preprocessor for Typst files.
//!
//! Handles two constructs that are impractical to inspect cleanly via `typst-eval`:
//!
//! 1. `#src(<src-key1>, <src-key2>, ...)`: custom citation macro evaluated lazily via `context`.
//!    Replacing calls with ASCII sentinel markers (`CITE_OPEN`/`CITE_CLOSE`) before eval lets
//!    [`crate::converter`] expand them into `Run::CiteGroup` afterward.
//! 2. `#bibitem("key", [body])`: bibliography declarations extracted before eval into
//!    `Vec<RawBibItem>` so `lib::compile` can splice explicit `Block::BibItem` blocks into IR.

/// Sentinel delimiters injected in place of `#src(...)` prior to `typst-eval`.
pub const CITE_OPEN: &str = "zzCITEMARKzz";
pub const CITE_CLOSE: &str = "zzCITEENDzz";

/// Single bibliography item extracted from source.
#[derive(Debug, Clone)]
pub struct RawBibItem {
    /// Key without leading `src-` prefix (e.g. `<src-k1>` maps to `"src-k1"` or `"k1"`).
    pub key: String,
    /// Raw Typst body markup converted into `Block::BibItem` in IR.
    pub body: String,
}

/// Output of preprocessing one Typst source file.
pub struct PreppedSource {
    pub text: String,
    pub bibitems: Vec<RawBibItem>,
}

/// Run both preprocessing passes on `source`.
pub fn preprocess(source: &str) -> PreppedSource {
    let (text, bibitems) = extract_bibitems(source);
    let text = replace_citations(&text);
    PreppedSource { text, bibitems }
}

include!("prep/citations.rs");
include!("prep/bibliography.rs");
include!("prep/tests.rs");
