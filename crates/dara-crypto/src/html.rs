//! HTML escaping for untrusted text.

/// Escape untrusted text for HTML element content and single- or double-quoted
/// attribute values.
///
/// Replaces `&`, `<`, `>`, `"` and `'` with character references. The output is
/// also valid for Telegram's HTML parse mode, which accepts numeric references.
#[must_use]
pub fn escape_html(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}
