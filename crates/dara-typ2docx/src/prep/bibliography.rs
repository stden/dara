/// Извлекает все вызовы `#bibitem("key", [body])` верхнего уровня из
/// исходника. Возвращает (текст без bibitem'ов, список `(key, body)`
/// в порядке появления). `[body]` может содержать вложенные `[...]` —
/// учитываем глубину скобок.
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
                // несбалансированный bibitem — оставляем как есть и идём дальше
                let Some(ch) = src[i..].chars().next() else {
                    break;
                };
                out.push(ch);
                i += ch.len_utf8();
                continue;
            };
            let inside = &src[after..close];
            if let Some((key, body)) = split_bibitem_args(inside) {
                items.push(RawBibItem { key, body });
                // Bibitem из source просто исчезает — финальный список
                // источников будет собран из `items` вручную.
                i = close + 1;
                continue;
            }
        }
        let Some(ch) = src[i..].chars().next() else {
            break;
        };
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

/// Разобрать аргументы `#bibitem("key", [body])`. Допускает строку
/// в одинарных или двойных кавычках для ключа; body — содержимое в
/// квадратных скобках с балансом.
fn split_bibitem_args(args: &str) -> Option<(String, String)> {
    let trimmed = args.trim();
    let bytes = trimmed.as_bytes();
    if bytes.is_empty() {
        return None;
    }

    // ── 1. Ключ-строка ───────────────────────────────────────────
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

    // ── 2. Запятая → body в [...] ───────────────────────────────
    let after_key = &trimmed[j + 1..];
    let body_start_rel = after_key.find('[')?;
    let body_open_abs = j + 1 + body_start_rel;
    let body_close = find_balanced_close(trimmed, body_open_abs + 1, '[', ']')?;
    let body = trimmed[body_open_abs + 1..body_close].to_string();
    Some((key, body))
}

/// Найти индекс символа закрытия (`close`), парного к открытию `open`,
/// при условии что `s[start..]` начинается ВНУТРИ открытой скобки
/// (то есть текущая глубина — 1). Учитывает строки в `"..."`.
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
            // Только двойная кавычка — строковый литерал. Апостроф (') в
            // markup/[body] (англ. possessive «drivers'», «don't») — обычный
            // текст, а не разделитель; ср. find_top_level_caption (figures.rs).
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
