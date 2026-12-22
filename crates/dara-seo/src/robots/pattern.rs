//! RFC 9309 path normalisation and wildcard matching.

/// Normalises a path or rule pattern for comparison (RFC 9309 section 2.2.2):
/// non-ASCII bytes are percent-encoded, escapes of unreserved characters are
/// decoded, and the remaining escapes use upper-case hex digits.
pub(super) fn normalize(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'%' {
            if let Some(decoded) = decode_escape(bytes, index) {
                push_byte(&mut out, decoded);
                index += 3;
                continue;
            }
        }
        if byte.is_ascii() {
            out.push(char::from(byte));
        } else {
            push_escape(&mut out, byte);
        }
        index += 1;
    }
    out
}

/// Decodes the two hex digits after the `%` at `at`.
fn decode_escape(bytes: &[u8], at: usize) -> Option<u8> {
    let high = hex_value(*bytes.get(at + 1)?)?;
    let low = hex_value(*bytes.get(at + 2)?)?;
    Some(high << 4 | low)
}

fn hex_value(byte: u8) -> Option<u8> {
    char::from(byte).to_digit(16).map(|digit| digit as u8)
}

/// Writes a decoded escape back: unreserved characters literally, others as `%XX`.
fn push_byte(out: &mut String, byte: u8) {
    if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
        out.push(char::from(byte));
    } else {
        push_escape(out, byte);
    }
}

fn push_escape(out: &mut String, byte: u8) {
    out.push_str(&format!("%{byte:02X}"));
}

/// Matches a normalised path against a normalised pattern, where `*` matches
/// any run of characters and a trailing `$` anchors the end of the path.
/// Without `$`, the pattern only has to match a prefix of the path.
pub(super) fn matches(pattern: &str, path: &str) -> bool {
    match pattern.strip_suffix('$') {
        Some(body) => glob(body.as_bytes(), path.as_bytes(), true),
        None => glob(pattern.as_bytes(), path.as_bytes(), false),
    }
}

/// Two-pointer wildcard matching with backtracking to the last `*`.
fn glob(pattern: &[u8], text: &[u8], anchored: bool) -> bool {
    let (mut p, mut t) = (0, 0);
    let mut last_star: Option<(usize, usize)> = None;
    loop {
        if p == pattern.len() && (!anchored || t == text.len()) {
            return true;
        }
        match pattern.get(p) {
            Some(b'*') => {
                last_star = Some((p, t));
                p += 1;
                continue;
            }
            Some(expected) if text.get(t) == Some(expected) => {
                p += 1;
                t += 1;
                continue;
            }
            _ => {}
        }
        match last_star {
            Some((star, consumed)) if consumed < text.len() => {
                last_star = Some((star, consumed + 1));
                p = star + 1;
                t = consumed + 1;
            }
            _ => return false,
        }
    }
}
