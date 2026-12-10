// ─────────────────────────────────────────────────────────────────────────────
// document_builder/headings.rs — OOXML paragraph emission.
//
// Emits paragraph blocks (`w:p` with `w:pPr` and inline runs):
//   * `write_heading`   — h1..h6 headings (`Heading{N}`, prefixes, `@ref` bookmarks)
//   * `write_paragraph` — body/bibitem paragraphs, first-line indent, line spacing
//   * `write_equation`  — display math centered via tab stops with optional `(N.M)`
//   * `write_list_at`   — recursive bullet/numbered lists with `ilvl`
//   * `write_caption`   — figure/table captions keeping `CT_PPrBase` element order
//
// Builder tracks `current_chapter`/`current_section` in emission order, writes raw
// XML into `&mut String` for strict OOXML child ordering (`pStyle -> keepNext ->
// spacing -> ind -> jc`), and right-aligns standalone appendix markers.
// ─────────────────────────────────────────────────────────────────────────────

fn write_heading(
    s: &mut String,
    level: u8,
    runs: &[Run],
    label: Option<&str>,
    numbered: bool,
    b: &mut Builder,
) {
    let style = format!("Heading{}", level.clamp(1, 6));
    s.push_str("<w:p><w:pPr>");
    let _ = write!(s, "<w:pStyle w:val=\"{style}\"/>");
    if level == 1 {
        s.push_str("<w:pageBreakBefore/>");
    }
    let outline = level.saturating_sub(1).min(5);
    let heading_align = if is_appendix_marker(runs) {
        "right"
    } else {
        "center"
    };
    let _ = write!(
        s,
        "<w:spacing w:before=\"240\" w:after=\"240\" w:line=\"360\" w:lineRule=\"auto\"/>\
         <w:ind w:firstLine=\"0\"/>\
         <w:jc w:val=\"{heading_align}\"/>\
         <w:outlineLvl w:val=\"{outline}\"/>"
    );
    s.push_str("</w:pPr>");

    let mut bookmark_id = None;
    if let Some(lbl) = label {
        let id = b.next_bookmark();
        bookmark_id = Some(id);
        let name = b.bookmark_for(lbl);
        write_bookmark_start(s, &name, id);
    }

    if numbered {
        let prefix = match level {
            1 => {
                b.current_chapter += 1;
                b.current_section = 0;
                Some(format!("ГЛАВА {}. ", b.current_chapter))
            }
            2 => {
                // Mirror `numbering::assign_numbers`: advance section counter for every numbered
                // H2 heading (emitting `{chapter}.{section}. ` even when `chapter == 0`) so
                // body prefixes match TOC and `@ref` numbers.
                b.current_section += 1;
                Some(format!("{}.{}. ", b.current_chapter, b.current_section))
            }
            _ => None,
        };
        if let Some(prefix) = prefix {
            let _ = write!(
                s,
                "<w:r><w:rPr><w:b/><w:bCs/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r>",
                escape_xml_text(&prefix)
            );
        }
    } else if level == 1 {
        b.current_section = 0;
    }

    write_heading_runs(s, runs, b);

    if let Some(id) = bookmark_id {
        write_bookmark_end(s, id);
    }

    s.push_str("</w:p>");
}

fn write_paragraph(
    s: &mut String,
    runs: &[Run],
    style: Option<&str>,
    align: Align,
    b: &mut Builder,
) {
    let is_code_listing = !runs.is_empty() && runs.iter().all(|run| matches!(run, Run::Code(_)));
    let effective_align = if is_code_listing { Align::Left } else { align };
    s.push_str("<w:p><w:pPr>");
    let name = style.unwrap_or("Normal");
    let _ = write!(s, "<w:pStyle w:val=\"{name}\"/>");
    if name == "Normal" {
        let first_line = if b.on_title_page {
            "0"
        } else if effective_align == Align::Both {
            "709"
        } else {
            "0"
        };
        let line = if b.on_title_page { "240" } else { "360" };
        let _ = write!(
            s,
            "<w:spacing w:before=\"0\" w:after=\"0\" w:line=\"{line}\" w:lineRule=\"auto\"/>\
             <w:ind w:firstLine=\"{first_line}\"/>"
        );
    }
    write_alignment(s, effective_align);
    s.push_str("</w:pPr>");
    write_runs(s, runs, b);
    s.push_str("</w:p>");
}

fn write_alignment(s: &mut String, align: Align) {
    match align {
        Align::Both => s.push_str("<w:jc w:val=\"both\"/>"),
        Align::Left => s.push_str("<w:jc w:val=\"left\"/>"),
        Align::Center => s.push_str("<w:jc w:val=\"center\"/>"),
        Align::Right => s.push_str("<w:jc w:val=\"right\"/>"),
    }
}

fn is_appendix_marker(runs: &[Run]) -> bool {
    let text = runs_plain_text(runs);
    let trimmed = text.trim();
    trimmed.starts_with("Приложение ") && !trimmed.contains('—')
}

fn runs_plain_text(runs: &[Run]) -> String {
    let mut out = String::new();
    for run in runs {
        match run {
            Run::Text { text, .. } | Run::Code(text) => out.push_str(text),
            Run::LineBreak => out.push(' '),
            Run::Hyperlink { body, .. } => out.push_str(&runs_plain_text(body)),
            _ => {}
        }
    }
    out
}

/// Shared paragraph spacing properties (0pt/6pt spacing + zero first-line indent)
/// for equation paragraphs.
const EQUATION_PARA_PROPS: &str =
    "<w:spacing w:before=\"120\" w:after=\"120\" w:line=\"360\" w:lineRule=\"auto\"/>\
     <w:ind w:firstLine=\"0\"/>";

/// Unnumbered equations use a centered paragraph (numbered equations use tab stops).
fn open_equation_paragraph(s: &mut String, style: &str) {
    let _ = write!(
        s,
        "<w:p><w:pPr><w:pStyle w:val=\"{style}\"/>{EQUATION_PARA_PROPS}<w:jc w:val=\"center\"/></w:pPr>"
    );
}

fn write_equation_math(s: &mut String, math: &crate::math_handler::MathNode) {
    // Emit only editable Office Math (OMML); a vanish plain-text duplicate would render twice.
    s.push_str(&math.to_omml_inline());
}

/// Wrap `inner` in `bookmarkStart`/`bookmarkEnd` when `label` is present.
fn with_optional_bookmark(
    s: &mut String,
    label: Option<&str>,
    b: &mut Builder,
    inner: impl FnOnce(&mut String),
) {
    let Some(lbl) = label else {
        inner(s);
        return;
    };
    let id = b.next_bookmark();
    let name = b.bookmark_for(lbl);
    write_bookmark_start(s, &name, id);
    inner(s);
    write_bookmark_end(s, id);
}

fn write_equation(
    s: &mut String,
    math: &crate::math_handler::MathNode,
    label: Option<&str>,
    number: Option<String>,
    b: &mut Builder,
) {
    let num_text = match number {
        Some(n) => format!("({n})"),
        None => label.map(|l| format!("({l})")).unwrap_or_default(),
    };

    // Case 1: unnumbered equation -> simple centered paragraph.
    if num_text.is_empty() {
        open_equation_paragraph(s, "Equation");
        with_optional_bookmark(s, label, b, |s| write_equation_math(s, math));
        s.push_str("</w:p>");
        return;
    }

    // Case 2: numbered equation -> single paragraph with center + right tab stops so the
    // formula centers and `(N.M)` aligns flush-right without extra wrapper tables.
    const CENTER_TAB_TWIPS: u32 = TEXT_WIDTH_TWIPS / 2;
    let _ = write!(
        s,
        "<w:p><w:pPr><w:pStyle w:val=\"Equation\"/>\
         <w:tabs><w:tab w:val=\"center\" w:pos=\"{CENTER_TAB_TWIPS}\"/>\
         <w:tab w:val=\"right\" w:pos=\"{TEXT_WIDTH_TWIPS}\"/></w:tabs>\
         <w:spacing w:before=\"0\" w:after=\"0\" w:line=\"360\" w:lineRule=\"auto\"/>\
         <w:ind w:firstLine=\"0\"/><w:jc w:val=\"left\"/></w:pPr>\
         <w:r><w:tab/></w:r>"
    );
    with_optional_bookmark(s, label, b, |s| write_equation_math(s, math));
    let _ = write!(
        s,
        "<w:r><w:tab/></w:r><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
        escape_xml_text(&num_text)
    );
}

fn write_list_at(s: &mut String, kind: ListKind, items: &[ListItem], ilvl: u32, b: &mut Builder) {
    let num_id = kind.ooxml_num_id();
    let lvl = ilvl.min(2);
    for item in items {
        s.push_str("<w:p><w:pPr>");
        let _ = write!(
            s,
            "<w:pStyle w:val=\"ListParagraph\"/>\
             <w:numPr><w:ilvl w:val=\"{lvl}\"/><w:numId w:val=\"{num_id}\"/></w:numPr>\
             <w:spacing w:before=\"0\" w:after=\"0\" w:line=\"360\" w:lineRule=\"auto\"/>\
             <w:ind w:firstLine=\"709\"/>\
             <w:jc w:val=\"both\"/>"
        );
        s.push_str("</w:pPr>");
        write_runs(s, &item.runs, b);
        s.push_str("</w:p>");
        if !item.children.is_empty() {
            let child_kind = item.child_list_kind.unwrap_or(kind);
            write_list_at(s, child_kind, &item.children, ilvl + 1, b);
        }
    }
}

fn write_caption(s: &mut String, prefix: &str, runs: &[Run], label: Option<&str>, b: &mut Builder) {
    // OOXML `CT_PPrBase` requires: `pStyle -> keepNext -> spacing -> ind -> jc`.
    s.push_str("<w:p><w:pPr><w:pStyle w:val=\"Caption\"/><w:keepNext/>");
    if prefix.starts_with("Таблица") {
        s.push_str(
            "<w:spacing w:before=\"120\" w:after=\"240\"/>\
             <w:ind w:firstLine=\"709\"/>\
             <w:jc w:val=\"both\"/>",
        );
    } else {
        s.push_str(
            "<w:spacing w:before=\"120\" w:after=\"240\"/>\
             <w:ind w:firstLine=\"0\"/>\
             <w:jc w:val=\"center\"/>",
        );
    }
    s.push_str("</w:pPr>");

    let mut bookmark_id = None;
    if let Some(lbl) = label {
        let id = b.next_bookmark();
        bookmark_id = Some(id);
        let name = b.bookmark_for(lbl);
        write_bookmark_start(s, &name, id);
    }

    let _ = write!(
        s,
        "<w:r><w:t xml:space=\"preserve\">{} – </w:t></w:r>",
        escape_xml_text(prefix)
    );
    write_runs(s, runs, b);

    if let Some(id) = bookmark_id {
        write_bookmark_end(s, id);
    }

    s.push_str("</w:p>");
}
