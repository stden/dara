/// Word TOC field pre-populated with rendered entries and cached `PAGEREF` page numbers.
///
/// Pre-populating entries without `w:dirty="true"` avoids Word's modal prompt about
/// updating fields from external documents on open while still allowing manual F9 updates.
fn write_toc(s: &mut String, title_runs: &[Run], depth: u8, b: &mut Builder) {
    if !title_runs.is_empty() {
        s.push_str("<w:p><w:pPr><w:pStyle w:val=\"TOCHeading\"/>");
        s.push_str("<w:ind w:firstLine=\"0\"/><w:jc w:val=\"center\"/>");
        s.push_str("</w:pPr>");
        write_runs(s, title_runs, b);
        s.push_str("</w:p>");
    }
    let depth = depth.clamp(1, 6);

    // Filter entries by requested depth so `#outline(depth: 2)` matches `TOC \o "1-2"`.
    let entries: Vec<TocEntry> = b
        .toc_entries
        .iter()
        .filter(|e| e.level <= depth)
        .cloned()
        .collect();

    // Open the Word TOC field in its own `<w:p>` container.
    let _ = write!(
        s,
        "<w:p><w:pPr><w:pStyle w:val=\"TOC1\"/></w:pPr>\
         <w:r><w:fldChar w:fldCharType=\"begin\"/></w:r>\
         <w:r><w:instrText xml:space=\"preserve\"> TOC \\o \"1-{depth}\" \\h \\z \\u </w:instrText></w:r>\
         <w:r><w:fldChar w:fldCharType=\"separate\"/></w:r>\
         </w:p>"
    );

    // Entries: heading hyperlink + dot leader tab + PAGEREF.
    for entry in &entries {
        write_toc_entry(s, entry, b);
    }

    // Close the Word TOC field.
    s.push_str("<w:p><w:r><w:fldChar w:fldCharType=\"end\"/></w:r></w:p>");
}

/// Single TOC paragraph: `number title ........ page`.
fn write_toc_entry(s: &mut String, entry: &TocEntry, b: &mut Builder) {
    let style = match entry.level {
        1 => "TOC1",
        2 => "TOC2",
        _ => "TOC3",
    };
    let _ = write!(s, "<w:p><w:pPr><w:pStyle w:val=\"{style}\"/>");
    s.push_str("<w:tabs><w:tab w:val=\"right\" w:leader=\"dot\" w:pos=\"9354\"/></w:tabs>");
    s.push_str("<w:ind w:firstLine=\"0\"/></w:pPr>");

    let bookmark = entry.bookmark.as_deref().map(|bm| b.bookmark_for(bm));

    // Mirror chapter heading formatting so level-1 TOC rows match heading prefixes.
    let visible_text = format_toc_visible_text(entry);
    let bold = entry.level == 1;

    if let Some(bm) = bookmark.as_deref() {
        let _ = write!(
            s,
            "<w:hyperlink w:anchor=\"{}\" w:history=\"1\">",
            escape_xml_attr(bm)
        );
        write_toc_visible_run(s, &visible_text, bold);
        s.push_str("<w:r><w:tab/></w:r>");
        write_toc_pageref(s, bm, entry.page);
        s.push_str("</w:hyperlink>");
    } else {
        write_toc_visible_run(s, &visible_text, bold);
        s.push_str("<w:r><w:tab/></w:r>");
    }
    s.push_str("</w:p>");
}

fn format_toc_visible_text(entry: &TocEntry) -> String {
    // Uppercase numbered level-1 chapter titles to match document headings.
    if entry.level == 1
        && !entry.number.is_empty()
        && entry.number.chars().all(|c| c.is_ascii_digit())
    {
        format!("ГЛАВА {}. {}", entry.number, entry.text.to_uppercase())
    } else if entry.level == 1 {
        entry.text.clone()
    } else if !entry.number.is_empty() {
        format!("{} {}", entry.number, entry.text)
    } else {
        entry.text.clone()
    }
}

fn write_toc_visible_run(s: &mut String, text: &str, bold: bool) {
    s.push_str("<w:r><w:rPr>");
    s.push_str("<w:rStyle w:val=\"Hyperlink\"/>");
    if bold {
        s.push_str("<w:b/>");
    }
    s.push_str("</w:rPr>");
    let _ = write!(
        s,
        "<w:t xml:space=\"preserve\">{}</w:t></w:r>",
        escape_xml_text(text)
    );
}

/// Emit a `PAGEREF` field pre-populated with the cached page number (`n` when
/// known from layout, falling back to `"1"` until F9 in Word).
fn write_toc_pageref(s: &mut String, bookmark: &str, page: Option<u32>) {
    let page_text = page.map(|n| n.to_string()).unwrap_or_else(|| "1".to_string());
    let _ = write!(
        s,
        "<w:r><w:fldChar w:fldCharType=\"begin\"/></w:r>\
         <w:r><w:instrText xml:space=\"preserve\"> PAGEREF {} \\h </w:instrText></w:r>\
         <w:r><w:fldChar w:fldCharType=\"separate\"/></w:r>\
         <w:r><w:t>{}</w:t></w:r>\
         <w:r><w:fldChar w:fldCharType=\"end\"/></w:r>",
        escape_xml_attr(bookmark),
        escape_xml_text(&page_text)
    );
}

