// ── Bullet list (markup `- ...`) ─────────────────────────────────────────

#[test]
fn bullet_list_renders_as_num_pr_items() {
    let src = "- пункт один\n- пункт два\n- пункт три\n";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);
    // Three items -> three numPr + three ListParagraph elements.
    assert_eq!(xml.matches("<w:numPr>").count(), 3);
    assert_eq!(
        xml.matches("<w:pStyle w:val=\"ListParagraph\"/>").count(),
        3
    );
    // All of them are bullets (numId=1).
    assert_eq!(xml.matches("<w:numId w:val=\"1\"/>").count(), 3);
}

#[test]
fn soft_wrapped_list_item_stays_in_one_word_list_paragraph() {
    let src = "- первый пункт переносится\nна следующую строку;\n- второй пункт.\n";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);

    assert_eq!(xml.matches("<w:numPr>").count(), 2);
    assert_eq!(
        xml.matches("<w:pStyle w:val=\"ListParagraph\"/>").count(),
        2
    );
    let first = paragraph_xml_containing(&xml, "первый пункт переносится");
    assert!(
        first.contains("на следующую строку;"),
        "перенос пункта должен остаться внутри того же Word-абзаца: {first}"
    );
    assert!(
        first.contains(
            "<w:spacing w:before=\"0\" w:after=\"0\" w:line=\"360\" w:lineRule=\"auto\"/>"
        ),
        "пункт списка должен явно сохранять межстрочный интервал 1,5: {first}"
    );
    assert!(
        first.contains("<w:jc w:val=\"both\"/>"),
        "пункт списка должен быть выровнен по ширине: {first}"
    );
}

#[test]
fn numbering_xml_uses_hyphen_and_parenthesis_markers() {
    let docx = compile_src("- маркированный пункт;\n+ нумерованный пункт.\n");
    let numbering = read_part(&docx, "word/numbering.xml");

    assert!(
        numbering.contains("<w:lvlText w:val=\"-\"/>"),
        "маркированные списки должны использовать дефис: {numbering}"
    );
    assert!(
        numbering.contains("<w:lvlText w:val=\"%1)\"/>"),
        "нумерованные списки должны использовать формат 1): {numbering}"
    );
    assert!(
        !numbering.contains("<w:lvlText w:val=\"•\"/>"),
        "ожидался дефис вместо буллита: {numbering}"
    );
}

#[test]
fn list_item_punctuation_survives_after_typst_expression() {
    let src = "#let month = [февраль]\n- сезонность:\nминимум — #month;\n- следующий пункт.\n";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);
    let first = paragraph_xml_containing(&xml, "сезонность:");

    assert!(
        first.contains("минимум — февраль")
            && first.contains("<w:t xml:space=\"preserve\">;</w:t>"),
        "пункт списка должен сохранить разделитель после Typst-подстановки: {first}"
    );
}

// ── Numbered list ────────────────────────────────────────────────────────

#[test]
fn enum_list_uses_numid_2() {
    let src = "+ alpha\n+ beta\n";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);
    assert!(xml.contains("<w:numId w:val=\"2\"/>"));
    assert_eq!(
        xml.matches("<w:pStyle w:val=\"ListParagraph\"/>").count(),
        2
    );
}

// ── Bold / italic ────────────────────────────────────────────────────────

#[test]
fn strong_and_emph_flags() {
    let src = "Это *жирно* и _курсив_.";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);
    assert!(
        xml.contains("<w:b/>"),
        "отсутствует <w:b/> для StrongElem: {xml}"
    );
    assert!(
        xml.contains("<w:i/>"),
        "отсутствует <w:i/> для EmphElem: {xml}"
    );
}

// ── Variable resolution by evaluator ─────────────────────────────────────

#[test]
fn variables_are_resolved_before_output() {
    let src = "#let x = 42\nЗначение: #x.";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);
    assert!(xml.contains("42"), "#x должен быть разрешён в 42: {xml}");
    // No leftover syntax fragments.
    assert!(!xml.contains("#x"));
}

// ── `#import` resolves relative to project root ──────────────────────────

#[test]
fn import_resolves_against_project_root() {
    let fx = Fixture::new("#import \"consts.typ\": *\nTotal: #amount.");
    std::fs::write(fx.root().join("consts.typ"), "#let amount = 42").unwrap();

    let xml = read_document_xml(&fx.compile());
    assert!(xml.contains("Total: 42"), "{xml}");
}
