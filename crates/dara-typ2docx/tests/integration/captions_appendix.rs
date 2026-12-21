// ── Table caption appears above the table ────────────────────────────────

#[test]
fn table_caption_is_above_table() {
    let src = "#figure(\n  table(columns: 2, [a], [b]),\n  caption: [Подпись],\n  kind: table,\n) <tbl_demo>\n";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);
    let caption_pos = xml.find("Подпись").expect("в xml нет текста подписи");
    let table_pos = xml.find("<w:tbl>").expect("в xml нет <w:tbl>");
    assert!(
        caption_pos < table_pos,
        "подпись таблицы оказалась после таблицы (caption@{caption_pos}, table@{table_pos})"
    );
}

#[test]
fn caption_style_uses_twelve_point_text() {
    let docx = compile_src("Текст.");
    let styles = read_part(&docx, "word/styles.xml");
    let caption = style_xml(&styles, "Caption");

    assert!(
        caption.contains("<w:rPr><w:sz w:val=\"24\"/></w:rPr>"),
        "стиль Caption должен наследовать 12 pt (sz=24): {caption}"
    );
}

#[test]
fn figure_and_table_caption_prefixes_are_not_bold() {
    let src = "= Глава\n\n#figure([Схема], caption: [Архитектура]) <fig_demo>\n\n#figure(\n  table(columns: 2, [a], [b]),\n  caption: [Данные],\n  kind: table,\n) <tbl_demo>\n";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);
    let figure_caption = paragraph_xml_containing(&xml, "Рисунок 1.1");
    let table_caption = paragraph_xml_containing(&xml, "Таблица 1.1");

    assert!(
        !figure_caption.contains("<w:b/>"),
        "в образцах подписи рисунков не выделяют префикс полужирным: {figure_caption}"
    );
    assert!(
        !table_caption.contains("<w:b/>"),
        "в образцах подписи таблиц не выделяют префикс полужирным: {table_caption}"
    );
}

// ── @ref to a table does not duplicate the supplement ────────────────────

#[test]
fn table_reference_uses_number_only() {
    let src = "= Глава\n\nВ таблице @tbl_demo показаны данные.\n\n#figure(\n  table(columns: 2, [a], [b]),\n  caption: [Подпись],\n  kind: table,\n) <tbl_demo>\n";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);
    assert!(xml.contains("В таблице "));
    assert!(
        !xml.contains("таблице таблица"),
        "@ref к таблице не должен добавлять слово «таблица» повторно: {xml}"
    );
    assert!(xml.contains(">1.1<"), "ожидали номер таблицы 1.1: {xml}");
}

// ── Appendices receive letter prefixes ───────────────────────────────────

#[test]
fn appendix_tables_use_letter_prefix() {
    let src = "= Глава\n\nТекст.\n\n= Приложения\n\n== Сводные таблицы\n\n#figure(\n  table(columns: 2, [a], [b]),\n  caption: [Подпись],\n  kind: table,\n) <tbl_app>\n";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);
    assert!(xml.contains("Приложение А"));
    assert!(
        xml.contains("Таблица А.1"),
        "таблица в приложении должна нумероваться буквой: {xml}"
    );
}

// ── Formula legend does not merge into one paragraph ─────────────────────

#[test]
fn where_explanation_splits_on_linebreaks() {
    let src = "$ R = D / N $\n\nгде: \\\n$D$ — число опытов; \\\n$N$ — число измерений.\n";
    let docx = compile_src(src);
    let xml = read_document_xml(&docx);
    assert!(
        !xml.contains("где:   — число опытов"),
        "строки «где» не должны склеиваться в один абзац: {xml}"
    );
    assert!(xml.contains(">где: <"));
    assert!(xml.contains("число опытов"));
    assert!(xml.contains("число измерений"));
}
