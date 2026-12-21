// ── Headings ─────────────────────────────────────────────────────────────

#[test]
fn headings_produce_heading_styles() {
    let src = "= Глава\n\n== Раздел\n\nТекст.";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);
    assert!(xml.contains("<w:pStyle w:val=\"Heading1\"/>"));
    assert!(xml.contains("<w:pStyle w:val=\"Heading2\"/>"));
    assert!(xml.contains("ГЛАВА"));
    assert!(xml.contains("Раздел"));
}

#[test]
fn heading_styles_are_fourteen_point_and_centered() {
    let docx = compile_src("== Раздел\n\nТекст.");
    let styles = read_part(&docx, "word/styles.xml");
    let heading1 = style_xml(&styles, "Heading1");
    let heading2 = style_xml(&styles, "Heading2");

    assert!(
        heading1.contains("<w:rPr><w:b/><w:caps/><w:sz w:val=\"28\"/></w:rPr>"),
        "заголовки глав набраны 14 pt: {heading1}"
    );
    assert!(
        heading2.contains(
            "<w:spacing w:before=\"240\" w:after=\"120\" w:line=\"360\" w:lineRule=\"auto\"/>"
        ),
        "стиль Heading2 должен задавать межстрочный интервал 1,5: {heading2}"
    );
    assert!(
        heading2.contains("<w:rPr><w:b/><w:sz w:val=\"28\"/></w:rPr>"),
        "заголовки параграфов набраны 14 pt: {heading2}"
    );
    assert!(
        heading2.contains("<w:jc w:val=\"center\"/>"),
        "заголовки параграфов центрируются: {heading2}"
    );
}

#[test]
fn definitions_heading_does_not_shift_chapter_numbering() {
    let src = "#heading(level: 1, numbering: none)[Определения, обозначения и сокращения]\n\n= Теория\n\n== Раздел\n\nТекст.";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);

    assert!(
        !xml.contains("ГЛАВА 1. ОПРЕДЕЛЕНИЯ"),
        "служебный раздел определений не должен становиться главой: {xml}"
    );
    assert!(
        xml.contains("ГЛАВА 1. "),
        "первая содержательная глава должна остаться главой 1: {xml}"
    );
    assert!(xml.contains("1.1. "));
}

// ── Paragraphs split on Parbreak ─────────────────────────────────────────

#[test]
fn parbreak_splits_paragraphs() {
    let src = "Первый абзац.\n\nВторой абзац.";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);
    // Two paragraphs with the expected content.
    assert!(xml.contains("Первый абзац."));
    assert!(xml.contains("Второй абзац."));
    // Content must not collapse into a single <w:t>.
    let ts: Vec<&str> = xml.matches("Первый абзац").collect();
    assert_eq!(ts.len(), 1);
    // Count of Normal-style paragraphs must be at least 2.
    let normals = xml.matches("<w:pStyle w:val=\"Normal\"/>").count();
    assert!(
        normals >= 2,
        "ожидали ≥2 Normal-абзацев, получили {normals}: {xml}"
    );
}

#[test]
fn styled_content_keeps_paragraph_structure() {
    let src = "#set text(size: 14pt)\nПервый абзац.\n\n= Заголовок\n\nВторой абзац.";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);
    let normals = xml.matches("<w:pStyle w:val=\"Normal\"/>").count();
    assert!(
        normals >= 2,
        "StyledElem не должен склеивать абзацы в один Normal-блок: {xml}"
    );
    assert!(
        xml.contains("<w:pStyle w:val=\"Heading1\"/>"),
        "StyledElem не должен скрывать структурный heading: {xml}"
    );
}

#[test]
fn english_apostrophes_stay_ascii() {
    let docx = compile_src("Don't Repeat Yourself. You Aren't Gonna Need It.");
    let xml = read_document_xml(&docx);

    assert!(
        xml.contains("Don't Repeat Yourself"),
        "английский апостроф должен остаться апострофом: {xml}"
    );
    assert!(
        xml.contains("You Aren't Gonna Need It"),
        "английский апостроф должен остаться апострофом: {xml}"
    );
    assert!(
        !xml.contains("Don‹t") && !xml.contains("Aren‹t"),
        "SmartQuoteElem не должен превращать апостроф в одинарную ёлочку: {xml}"
    );
}

// ── Inline math ──────────────────────────────────────────────────────────

#[test]
fn inline_math_emits_single_editable_omml() {
    let src = "Имеем $x^2 + y^2 = z^2$ в тексте.";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);
    assert!(
        xml.contains("<m:oMath>"),
        "inline-формула должна быть редактируемым OMML: {xml}"
    );
    assert!(
        !xml.contains("<w:vanish/>"),
        "OMML формулы не должен скрываться (vanish не прячет Office Math): {xml}"
    );
    assert!(
        !xml.contains("x^2 + y^2 = z^2"),
        "формула не должна дублироваться плоским текстовым слоем: {xml}"
    );
    assert!(
        xml.contains("Имеем") && xml.contains("в тексте"),
        "окружающий текст абзаца сохраняется: {xml}"
    );
}

#[test]
fn where_explanation_keeps_variable_as_omml_only() {
    let src = "$r$ — радиус окружности.";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);

    assert!(
        xml.contains("<m:oMath>"),
        "переменная r должна идти редактируемым OMML: {xml}"
    );
    assert!(!xml.contains("<w:vanish/>"));
    assert!(
        xml.contains("<w:t xml:space=\"preserve\"> — радиус"),
        "пояснение после формулы остаётся обычным текстом: {xml}"
    );
    assert!(
        !xml.contains("<w:t xml:space=\"preserve\">r</w:t>"),
        "переменная не должна дублироваться плоским текстом рядом с OMML: {xml}"
    );
}

// ── Display math ─────────────────────────────────────────────────────────

#[test]
fn display_math_emits_single_editable_omml_and_number() {
    let src = "$ v_i = d / t times 60 $ <eq_speed>\n";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);

    assert!(
        xml.contains("<m:oMath>"),
        "выключная формула должна быть редактируемым OMML: {xml}"
    );
    assert!(
        !xml.contains("<w:vanish/>"),
        "OMML выключной формулы не должен скрываться: {xml}"
    );
    assert!(
        !xml.contains("v_i = d / t × 60"),
        "выключная формула не должна дублироваться плоским текстом: {xml}"
    );
    assert!(
        xml.contains("<w:pStyle w:val=\"Equation\"/>"),
        "формула должна сохранять единый стиль Equation: {xml}"
    );
    assert!(xml.contains("(1)"));
    assert!(xml.contains("eq_speed"));
}

#[test]
fn numbered_display_math_uses_tabbed_paragraph() {
    let src = "$ v_i = d / t times 60 $ <eq_speed>\n";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);
    let equation = paragraph_xml_containing(&xml, "(1)");

    // A numbered equation is a single paragraph with center and right tab stops.
    assert!(
        !equation.contains("<w:tbl>"),
        "нумерованная формула не должна оборачиваться в таблицу: {equation}"
    );
    assert!(
        equation.contains("<w:tab w:val=\"center\"") && equation.contains("<w:tab w:val=\"right\""),
        "абзац формулы должен задавать центр- и правый табуляторы: {equation}"
    );
    assert!(
        equation.contains("<m:oMath>") && equation.contains("(1)"),
        "абзац должен содержать OMML-формулу и её номер «(1)»: {equation}"
    );
}

#[test]
fn numbered_display_math_emits_editable_omml_without_duplicate() {
    let src = "$ v_i = d / t times 60 $ <eq_speed>\n";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);

    assert!(
        xml.contains("<m:oMath>") && !xml.contains("<w:vanish/>"),
        "нумерованная формула — видимый редактируемый OMML без скрытия: {xml}"
    );
    assert!(
        !xml.contains("v_i = d / t × 60"),
        "нумерованная формула не должна дублироваться плоским текстом: {xml}"
    );
    assert!(xml.contains("(1)"));
}
