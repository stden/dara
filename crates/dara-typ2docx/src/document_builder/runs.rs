// ─────────────────────────────────────────────────────────────────────────────
// document_builder/runs.rs — эмиссия runs и закладок, а также «технический
// подвал» XML-эскейпинга и санитизации bookmark-имён.
//
// Что лежит здесь
// --------------
//   * `write_runs`         — диспетчер по `Run` (текст/код/перенос/inline-math/
//                            гиперссылка/Ref/Cite/CiteGroup);
//   * `write_heading_runs` — те же runs, но с принудительным bold-усилением
//                            (заголовки полужирные по 5-07);
//   * `write_text_run`     — единственный путь к `<w:r>` с rPr; собирает
//                            bold/italic/underline/size/hyperlink-style;
//   * `write_code_run`     — моноширинный Consolas, 10 pt; разбивает текст
//                            на `<w:br/>` для многострочных листингов;
//   * `write_bibitem`      — отдельный сборщик для `Block::BibItem` с
//                            «висячим» отступом 1,0 см и нумерацией «N. »;
//   * `write_bookmark_*`   — парная запись `<w:bookmarkStart/End>` для @ref;
//   * `word_bookmark_base` — санитизация Typst-метки до валидного имени
//                            закладки Word (см. ниже);
//   * `fnv1a64`            — некриптостойкий 64-бит хеш для дедупликации
//                            inline-картинок без пути;
//   * `escape_xml_*`       — XML-эскейпинг.
//
// Архитектурные решения
// --------------------
// 1. **Все три модели цитирования (Ref / Cite / CiteGroup) — гиперссылки на
//    bookmark внутри документа.** Word поддерживает два способа: REF-поле
//    (`<w:fldChar>` + `<w:instrText> REF bm</w:instrText>`) и
//    `<w:hyperlink w:anchor="bm">`. REF-поле требует пересчёта при F9 и
//    в LibreOffice ведёт себя нестабильно; гиперссылка работает в обоих и
//    нативно навигируется по Ctrl+Click. Минус — текст ссылки фиксируется
//    на момент сборки .docx, а не пересчитывается при изменении нумерации
//    в Word; это приемлемо, потому что весь рендер у нас детерминированный
//    через `numbering::assign_numbers`.
// 2. **Имена закладок для источников фиксированные — `src_{N}`.** Это даёт
//    стабильные якоря, не зависящие от ключа источника (`@gost`,
//    `@морозов_2023`), которые в Typst могут содержать любой Unicode и
//    были бы непригодны для Word. Связка ключ → номер живёт в
//    `Builder::cite_index`, заполняется проходом нумерации.
// 3. **`word_bookmark_base` транслитерирует кириллицу.** Word требует:
//    имя закладки ≤ 40 символов, начинается с буквы или `_`, далее —
//    буквы/цифры/`_`. Кириллица технически разрешена в современных
//    версиях, но многие интеграции (валидаторы, инструменты сравнения,
//    LibreOffice) считают её небезопасной. Транслит — однопроходный, в
//    том же файле, без зависимости от внешних крейтов (`deunicode` тянет
//    мегабайт таблиц).
// 4. **FNV-1a, а не SHA-256 / Blake3.** Дедупликация картинок — локальный
//    HashMap в одном процессе сборки; коллизия означает, что в .docx
//    попадёт одно изображение вместо двух, что заметно глазами
//    в .NET-линтере и Behave-сценариях. Криптостойкость не нужна,
//    а лишняя зависимость в `Cargo.toml` — нужна ещё меньше.
// 5. **Гиперссылки в bibitem стилизуются через `rStyle w:val="Hyperlink"`
//    в rPr, а не через жёстко прописанный синий цвет.** Стиль `Hyperlink`
//    определён в `word/styles.xml` (см. `package.rs`); это позволяет
//    Word менять оформление гиперссылок по теме документа.
// 6. **`escape_xml_text` не экранирует кавычки.** Это сделано в отдельной
//    `escape_xml_attr` (text-узел `<w:t>foo</w:t>` не требует экранирования
//    `"`, а атрибут `name="..."` — требует). Разделение исключает
//    over-escaping и облегчает чтение диффа docx-strict-eq.
// ─────────────────────────────────────────────────────────────────────────────

fn write_bibitem(s: &mut String, entry: &crate::ir::BibEntry, b: &mut Builder) {
    s.push_str("<w:p><w:pPr>");
    s.push_str("<w:pStyle w:val=\"Bibitem\"/>");
    s.push_str(
        "<w:spacing w:before=\"60\" w:after=\"60\"/>\
         <w:ind w:left=\"567\" w:hanging=\"567\" w:firstLine=\"0\"/>\
         <w:jc w:val=\"both\"/>",
    );
    s.push_str("</w:pPr>");

    let id = b.next_bookmark();
    let n = b.cite_index.get(&entry.key).copied().unwrap_or(0);
    let bookmark = if n > 0 {
        source_bookmark(n)
    } else {
        b.bookmark_for(&entry.key)
    };
    write_bookmark_start(s, &bookmark, id);

    let _ = write!(s, "<w:r><w:t xml:space=\"preserve\">{n}. </w:t></w:r>");
    write_runs(s, &entry.runs, b);

    write_bookmark_end(s, id);
    s.push_str("</w:p>");
}

fn write_bookmark_start(s: &mut String, name: &str, id: BookmarkId) {
    let _ = write!(
        s,
        "<w:bookmarkStart w:id=\"{id}\" w:name=\"{}\"/>",
        escape_xml_attr(name)
    );
}

fn write_bookmark_end(s: &mut String, id: BookmarkId) {
    let _ = write!(s, "<w:bookmarkEnd w:id=\"{id}\"/>");
}

fn write_runs(s: &mut String, runs: &[Run], b: &mut Builder) {
    for run in runs {
        match run {
            Run::Text { text, style, size } => {
                write_text_run(s, text, *style, *size, false);
            }
            Run::Code(text) => write_code_run(s, text),
            Run::LineBreak => s.push_str("<w:r><w:br/></w:r>"),
            Run::InlineMath(m) => {
                s.push_str(&m.to_omml_inline());
            }
            Run::Hyperlink { url, body } => {
                let rid = b.add_hyperlink(url);
                let _ = write!(s, "<w:hyperlink r:id=\"{rid}\" w:history=\"1\">");
                if body.is_empty() {
                    write_text_run(s, url, TextStyle::Normal, None, true);
                } else {
                    write_hyperlink_body(s, body, b);
                }
                s.push_str("</w:hyperlink>");
            }
            Run::Ref { target } => {
                if let Some(resolved) = b.labels.get(target).cloned() {
                    let anchor = b
                        .cite_index
                        .get(target)
                        .map(|&n| source_bookmark(n))
                        .unwrap_or_else(|| b.bookmark_for(target));
                    let _ = write!(
                        s,
                        "<w:hyperlink w:anchor=\"{}\" w:history=\"1\">",
                        escape_xml_attr(&anchor)
                    );
                    write_text_run(s, &resolved.ref_text, TextStyle::Normal, None, true);
                    s.push_str("</w:hyperlink>");
                } else {
                    write_text_run(s, &format!("[{target}?]"), TextStyle::Normal, None, false);
                }
            }
            Run::Cite { key } => {
                if let Some(&n) = b.cite_index.get(key) {
                    let anchor = source_bookmark(n);
                    let _ = write!(
                        s,
                        "<w:hyperlink w:anchor=\"{}\" w:history=\"1\">",
                        escape_xml_attr(&anchor)
                    );
                    write_text_run(s, &format!("[{n}]"), TextStyle::Normal, None, true);
                    s.push_str("</w:hyperlink>");
                } else {
                    write_text_run(s, "[?]", TextStyle::Normal, None, false);
                }
            }
            Run::CiteGroup { keys } => {
                // [N1, N2, N3] — общие квадратные скобки, каждое число —
                // самостоятельная гиперссылка на свой bibitem.
                write_text_run(s, "[", TextStyle::Normal, None, false);
                for (idx, key) in keys.iter().enumerate() {
                    if idx > 0 {
                        write_text_run(s, ", ", TextStyle::Normal, None, false);
                    }
                    if let Some(&n) = b.cite_index.get(key) {
                        let anchor = source_bookmark(n);
                        let _ = write!(
                            s,
                            "<w:hyperlink w:anchor=\"{}\" w:history=\"1\">",
                            escape_xml_attr(&anchor)
                        );
                        write_text_run(s, &n.to_string(), TextStyle::Normal, None, true);
                        s.push_str("</w:hyperlink>");
                    } else {
                        write_text_run(s, "?", TextStyle::Normal, None, false);
                    }
                }
                write_text_run(s, "]", TextStyle::Normal, None, false);
            }
        }
    }
}

/// Эмиссия тела гиперссылки. Прежняя ветка `write_runs` обрабатывала только
/// `Text`/`LineBreak` и роняла `Code`/`InlineMath`/`Ref`/`Cite`/`CiteGroup`,
/// оставляя пустой `<w:hyperlink></w:hyperlink>` (видимый текст ссылки терялся
/// целиком). Здесь обрабатываются все варианты. Вложенный `<w:hyperlink>`
/// недопустим в OOXML, поэтому для `Ref`/`Cite`/`CiteGroup` выводится только их
/// видимый текст со стилем гиперссылки — без второго w:hyperlink.
fn write_hyperlink_body(s: &mut String, body: &[Run], b: &Builder) {
    for run in body {
        match run {
            Run::Text { text, style, size } => write_text_run(s, text, *style, *size, true),
            Run::Code(text) => write_code_run(s, text),
            Run::LineBreak => s.push_str("<w:r><w:br/></w:r>"),
            Run::InlineMath(m) => {
                s.push_str(&m.to_omml_inline());
            }
            Run::Ref { target } => {
                let text = b
                    .labels
                    .get(target)
                    .map(|resolved| resolved.ref_text.clone())
                    .unwrap_or_else(|| format!("[{target}?]"));
                write_text_run(s, &text, TextStyle::Normal, None, true);
            }
            Run::Cite { key } => {
                let text = b
                    .cite_index
                    .get(key)
                    .map(|n| format!("[{n}]"))
                    .unwrap_or_else(|| "[?]".to_string());
                write_text_run(s, &text, TextStyle::Normal, None, true);
            }
            Run::CiteGroup { keys } => {
                let nums = keys
                    .iter()
                    .map(|key| {
                        b.cite_index
                            .get(key)
                            .map(|n| n.to_string())
                            .unwrap_or_else(|| "?".to_string())
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                write_text_run(s, &format!("[{nums}]"), TextStyle::Normal, None, true);
            }
            Run::Hyperlink { body, .. } => write_hyperlink_body(s, body, b),
        }
    }
}

fn write_code_run(s: &mut String, text: &str) {
    s.push_str(
        "<w:r><w:rPr>\
         <w:rFonts w:ascii=\"Consolas\" w:hAnsi=\"Consolas\" w:cs=\"Consolas\"/>\
         <w:sz w:val=\"20\"/><w:szCs w:val=\"20\"/>\
         </w:rPr>",
    );
    for (idx, line) in text.split('\n').enumerate() {
        if idx > 0 {
            s.push_str("<w:br/>");
        }
        let _ = write!(
            s,
            "<w:t xml:space=\"preserve\">{}</w:t>",
            escape_xml_text(line)
        );
    }
    s.push_str("</w:r>");
}

fn write_heading_runs(s: &mut String, runs: &[Run], b: &mut Builder) {
    for run in runs {
        match run {
            Run::Text { text, style, .. } => {
                write_text_run(s, text, style.with_bold(), None, false)
            }
            Run::Code(text) => write_text_run(s, text, TextStyle::Bold, None, false),
            Run::LineBreak => s.push_str("<w:r><w:br/></w:r>"),
            Run::InlineMath(m) => {
                s.push_str(&m.to_omml_inline());
            }
            Run::Hyperlink { url, body } => {
                let rid = b.add_hyperlink(url);
                let _ = write!(s, "<w:hyperlink r:id=\"{rid}\" w:history=\"1\">");
                write_heading_runs(s, body, b);
                s.push_str("</w:hyperlink>");
            }
            Run::Ref { target } => {
                if let Some(resolved) = b.labels.get(target).cloned() {
                    write_text_run(s, &resolved.ref_text, TextStyle::Bold, None, false);
                } else {
                    write_text_run(s, &format!("[{target}?]"), TextStyle::Bold, None, false);
                }
            }
            Run::Cite { key } => {
                write_text_run(s, &format!("[{key}]"), TextStyle::Bold, None, false)
            }
            Run::CiteGroup { keys } => {
                write_text_run(
                    s,
                    &format!("[{}]", keys.join(", ")),
                    TextStyle::Bold,
                    None,
                    false,
                )
            }
        }
    }
}

fn write_text_run(
    s: &mut String,
    text: &str,
    style: TextStyle,
    size: Option<u32>,
    hyperlink_style: bool,
) {
    let bold = style.is_bold();
    let italic = style.is_italic();
    let underline = style.is_underline();
    s.push_str("<w:r>");
    if bold || italic || underline || size.is_some() || hyperlink_style {
        s.push_str("<w:rPr>");
        if hyperlink_style {
            s.push_str("<w:rStyle w:val=\"Hyperlink\"/>");
        }
        if bold {
            s.push_str("<w:b/><w:bCs/>");
        }
        if italic {
            s.push_str("<w:i/><w:iCs/>");
        }
        // Явный кегль (#text(size:)) в половинках пункта — <w:sz>/<w:szCs>.
        // Порядок детей <w:rPr> фиксирован схемой OOXML (EG_RPrBase):
        // sz/szCs идут ПЕРЕД u, иначе валидатор даёт Sch_UnexpectedElement.
        if let Some(half_points) = size {
            let _ = write!(s, "<w:sz w:val=\"{half_points}\"/><w:szCs w:val=\"{half_points}\"/>");
        }
        if underline {
            s.push_str("<w:u w:val=\"single\"/>");
        }
        s.push_str("</w:rPr>");
    }
    let _ = write!(
        s,
        "<w:t xml:space=\"preserve\">{}</w:t>",
        escape_xml_text(text)
    );
    s.push_str("</w:r>");
}

/// FNV-1a 64-bit. Используется для дедупликации inline-картинок без пути.
/// Не криптостойкий, но коллизия требует подбора — для локального ключа в
/// HashMap этого достаточно, и не тянет лишних зависимостей в `Cargo.toml`.
fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn escape_xml_text(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn escape_xml_attr(s: &str) -> String {
    escape_xml_text(s).replace('"', "&quot;")
}

fn source_bookmark(number: u32) -> String {
    format!("src_{number}")
}

fn word_bookmark_base(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if c == '_' {
            push_bookmark_separator(&mut out);
        } else if let Some(part) = cyrillic_bookmark_part(c) {
            out.push_str(part);
        } else if !out.ends_with('_') {
            push_bookmark_separator(&mut out);
        }
    }

    let trimmed = out.trim_matches('_').to_string();
    let mut base = if trimmed.is_empty() {
        "bm".to_string()
    } else {
        trimmed
    };
    if !matches!(
        base.as_bytes().first(),
        Some(b'A'..=b'Z' | b'a'..=b'z' | b'_')
    ) {
        base = format!("bm_{base}");
    }
    truncate_chars(&base, 40)
}

fn push_bookmark_separator(out: &mut String) {
    if !out.is_empty() && !out.ends_with('_') {
        out.push('_');
    }
}

fn cyrillic_bookmark_part(c: char) -> Option<&'static str> {
    let lower = c.to_lowercase().next().unwrap_or(c);
    Some(match lower {
        'а' => "a",
        'б' => "b",
        'в' => "v",
        'г' => "g",
        'д' => "d",
        'е' | 'ё' => "e",
        'ж' => "zh",
        'з' => "z",
        'и' => "i",
        'й' => "y",
        'к' => "k",
        'л' => "l",
        'м' => "m",
        'н' => "n",
        'о' => "o",
        'п' => "p",
        'р' => "r",
        'с' => "s",
        'т' => "t",
        'у' => "u",
        'ф' => "f",
        'х' => "h",
        'ц' => "c",
        'ч' => "ch",
        'ш' => "sh",
        'щ' => "sch",
        'ъ' | 'ь' => "",
        'ы' => "y",
        'э' => "e",
        'ю' => "yu",
        'я' => "ya",
        _ => return None,
    })
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

// ─── Динамические части пакета ────────────────────────────────────────────
