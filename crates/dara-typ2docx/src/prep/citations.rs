/// Replace `#src(<src-k1>, <src-k2>, ...)` with `zzCITEMARKzz src-k1,src-k2 zzCITEENDzz`,
/// preserving surrounding whitespace and skipping string literals.
pub fn replace_citations(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let bytes = src.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if let Some(next) = copy_ignored_span(src, i, &mut out) {
            i = next;
            continue;
        }
        // Fast check: only inspect substrings starting with `#`.
        if bytes[i] == b'#' && src[i..].starts_with("#src(") {
            let after = i + "#src(".len();
            if let Some(close) = find_balanced_close(src, after, '(', ')') {
                let inside = &src[after..close];
                let keys: Vec<String> = collect_label_keys(inside);
                if !keys.is_empty() {
                    out.push_str(CITE_OPEN);
                    out.push(' ');
                    out.push_str(&keys.join(","));
                    out.push(' ');
                    out.push_str(CITE_CLOSE);
                    i = close + 1; // skip closing ')'
                    continue;
                }
            }
        }
        let ch = src[i..].chars().next().unwrap_or_default();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Extract all `<key>` / `<src-key>` labels from `#src(...)` arguments, normalized with `src-`.
fn collect_label_keys(args: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let bytes = args.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<'
            && let Some(close) = args[i..].find('>')
        {
            let raw = args[i + 1..i + close].trim();
            if !raw.is_empty() && raw.chars().all(is_label_char) {
                let normalized = if let Some(stripped) = raw.strip_prefix("src-") {
                    format!("src-{stripped}")
                } else {
                    format!("src-{raw}")
                };
                keys.push(normalized);
            }
            i += close + 1;
            continue;
        }
        i += 1;
    }
    keys
}

fn is_label_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ':'
}

