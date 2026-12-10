// ── Font size (#text(size:)) ───────────────────────────────────────────
//
// Thesis title pages vary font sizes across sections (10 pt header, 30 pt main
// title, 16 pt topic). The converter must forward explicit `#text(size:)` into
// run properties `<w:sz>` / `<w:szCs>` (measured in half-points).

#[test]
fn explicit_text_size_emits_w_sz() {
    // 18 pt -> 36 half-points.
    let docx = compile_src("#text(size: 18pt)[Крупный заголовок]\n\nОбычный текст.");
    let xml = read_document_xml(&docx);
    assert!(
        xml.contains("<w:sz w:val=\"36\"/><w:szCs w:val=\"36\"/>"),
        "явный #text(size: 18pt) должен дать <w:sz w:val=\"36\">: {xml}"
    );
}

#[test]
fn explicit_text_weight_emits_bold_run() {
    let docx = compile_src("#text(weight: \"bold\")[Жирная строка]\n\nОбычный текст.");
    let xml = read_document_xml(&docx);
    let bold = paragraph_xml_containing(&xml, "Жирная строка");
    let normal = paragraph_xml_containing(&xml, "Обычный текст.");
    assert!(
        bold.contains("<w:b/><w:bCs/>"),
        "явный #text(weight: \"bold\") должен дать жирный run: {bold}"
    );
    assert!(
        !normal.contains("<w:b/><w:bCs/>"),
        "обычный текст не должен становиться жирным: {normal}"
    );
}

#[test]
fn nested_text_size_overrides_outer() {
    // Nested #text(size:) overrides the outer one.
    let docx = compile_src("#text(size: 30pt)[Большой #text(size: 10pt)[маленький] снова большой]");
    let xml = read_document_xml(&docx);
    assert!(
        xml.contains("<w:sz w:val=\"60\"/>"),
        "внешние 30 pt → <w:sz w:val=\"60\">: {xml}"
    );
    assert!(
        xml.contains("<w:sz w:val=\"20\"/>"),
        "вложенные 10 pt → <w:sz w:val=\"20\">: {xml}"
    );
}

#[test]
fn body_text_without_size_emits_no_w_sz() {
    // Text without an explicit size must not get inline <w:sz>;
    // body font size comes from the Normal style.
    let docx = compile_src("Обычный абзац без выделений.");
    let xml = read_document_xml(&docx);
    assert!(
        !xml.contains("<w:sz "),
        "текст без #text(size:) не должен получать инлайновый <w:sz>: {xml}"
    );
}
