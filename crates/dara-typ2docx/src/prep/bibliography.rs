/// Extract all top-level `#bibitem("key", [body])` calls from `src`, returning
/// `(stripped_source, items)` in encounter order while tracking nested brackets.
pub fn extract_bibitems(src: &str) -> (String, Vec<RawBibItem>) {
    let mut out = String::with_capacity(src.len());
    let mut items = Vec::new();
    let bytes = src.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if let Some(next) = copy_ignored_span(src, i, &mut out) {
            i = next;
            continue;
        }
        if bytes[i] == b'#' && src[i..].starts_with("#bibitem(") {
            let after = i + "#bibitem(".len();
            let Some(close) = find_balanced_close(src, after, '(', ')') else {
                // Unbalanced `#bibitem(` call: copy verbatim and continue scanning.
                let ch = src[i..].chars().next().unwrap_or_default();
                out.push(ch);
                i += ch.len_utf8();
                continue;
            };
            let inside = &src[after..close];
            if let Some((key, body)) = split_bibitem_args(inside) {
                items.push(RawBibItem { key, body });
                // Strip the `#bibitem(...)` call; bibliography items are emitted from `items`.
                i = close + 1;
                continue;
            }
        }
        let ch = src[i..].chars().next().unwrap_or_default();
        out.push(ch);
        i += ch.len_utf8();
    }
    (out, items)
}

fn copy_ignored_span(src: &str, i: usize, out: &mut String) -> Option<usize> {
    let rest = &src[i..];
    if rest.starts_with("//") {
        let len = rest.find('\n').unwrap_or(rest.len());
        out.push_str(&rest[..len]);
        return Some(i + len);
    }
    if rest.starts_with("/*") {
        let len = rest.find("*/").map(|pos| pos + 2)?;
        out.push_str(&rest[..len]);
        return Some(i + len);
    }
    if rest.starts_with('"') {
        let len = string_span_len(rest);
        out.push_str(&rest[..len]);
        return Some(i + len);
    }
    None
}

fn string_span_len(s: &str) -> usize {
    let bytes = s.as_bytes();
    let mut i = 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if bytes[i] == b'"' {
            return i + 1;
        }
        i += 1;
    }
    s.len()
}

/// Parse `#bibitem("key", [body])` arguments (single- or double-quoted key + balanced `[body]`).
fn split_bibitem_args(args: &str) -> Option<(String, String)> {
    let trimmed = args.trim();
    let bytes = trimmed.as_bytes();
    if bytes.is_empty() {
        return None;
    }

    // ── 1. Quoted key string ──────────────────────────────────────
    let quote = bytes[0] as char;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let mut j = 1;
    while j < bytes.len() && bytes[j] as char != quote {
        if bytes[j] == b'\\' && j + 1 < bytes.len() {
            j += 2;
            continue;
        }
        j += 1;
    }
    if j >= bytes.len() {
        return None;
    }
    let key = trimmed[1..j].to_string();

    // ── 2. Comma -> `[body]` ─────────────────────────────────────
    let after_key = &trimmed[j + 1..];
    let body_start_rel = after_key.find('[')?;
    let body_open_abs = j + 1 + body_start_rel;
    let body_close = find_balanced_close(trimmed, body_open_abs + 1, '[', ']')?;
    let body = trimmed[body_open_abs + 1..body_close].to_string();
    Some((key, body))
}

/// Find matching `close` delimiter for `open` starting just inside an opened group,
/// ignoring double-quoted string literals.
fn find_balanced_close(s: &str, start: usize, open: char, close: char) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut depth = 1i32;
    let mut i = start;
    let mut in_str = false;
    while i < bytes.len() {
        let c = bytes[i];
        if in_str {
            if c == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if c == b'"' {
                in_str = false;
            }
        } else if c == b'"' {
            // Only double quotes delimit Typst string literals; apostrophes inside markup
            // (e.g. `drivers'` or `don't`) are ordinary text rather than delimiters.
            in_str = true;
        } else if c as char == open {
            depth += 1;
        } else if c as char == close {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}
