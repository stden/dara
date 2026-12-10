/// Reserved extension hook for building a `BibEntry` directly from Typst `Content`
/// (if `#bibitem("k", [...])` is ever modeled as a native element rather than
/// extracted during source preprocessing). Kept for future extensibility.
#[allow(dead_code)]
pub fn bibentry_from_args(_key: &str, _body: &Content) -> Option<BibEntry> {
    None
}
