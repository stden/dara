//! Small text helpers shared by the parsers.

/// Bytes inspected by [`looks_like_html`].
const SNIFF_BYTES: usize = 64;

/// Returns `true` when `body` starts like an HTML document.
///
/// Single-page applications often answer `/robots.txt`, `/sitemap.xml` or
/// `/llms.txt` with their HTML shell and status `200`; use this to tell such a
/// fallback apart from the real file.
///
/// ```
/// assert!(dara_seo::looks_like_html("<!DOCTYPE html><html></html>"));
/// assert!(!dara_seo::looks_like_html("User-agent: *\nAllow: /\n"));
/// ```
#[must_use]
pub fn looks_like_html(body: &str) -> bool {
    let head = body.trim_start_matches('\u{feff}').trim_start();
    let head = prefix_within(head, SNIFF_BYTES).0.to_ascii_lowercase();
    ["<!doctype html", "<html", "<head"]
        .iter()
        .any(|marker| head.starts_with(marker))
}

/// Returns the longest prefix of `input` that fits in `max_bytes` and ends on a
/// char boundary, plus whether anything was cut.
pub(crate) fn prefix_within(input: &str, max_bytes: usize) -> (&str, bool) {
    if input.len() <= max_bytes {
        return (input, false);
    }
    let mut end = max_bytes;
    while !input.is_char_boundary(end) {
        end -= 1;
    }
    (&input[..end], true)
}

/// Collapses runs of whitespace into single spaces and trims both ends.
pub(crate) fn collapse_whitespace(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Cuts `text` to at most `max_chars` characters and reports whether it did.
pub(crate) fn truncate_chars(text: &mut String, max_chars: usize) -> bool {
    match text.char_indices().nth(max_chars) {
        Some((end, _)) => {
            text.truncate(end);
            true
        }
        None => false,
    }
}

/// Counts whitespace-separated words that contain at least one letter or digit.
pub(crate) fn count_words(text: &str) -> usize {
    text.split_whitespace()
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .count()
}
