// Typst flowchart -> native Word shapes.
//
// Scenario: a small document with two nodes and one edge, wrapped in
// `#figure(..., caption: [...], kind: image)`, should emit in
// `word/document.xml`:
//  * a `<wpg:wgp ...>` group;
//  * node preset geometries (`prst="rect"`, `prst="diamond"`);
//  * a `straightConnector1` connector line with an arrowhead;
//  * figure caption in standard "Figure 1 - ..." format (via normal figure caption handling).

#[test]
fn flowchart_emits_native_drawingml_shapes() {
    let source = r#"
#metadata((
  kind: "блок-схема",
  узлы: (
    (id: "a", подпись: "Старт",  форма: "эллипс",      колонка: 0, строка: 0),
    (id: "b", подпись: "Расчёт", форма: "rect",         колонка: 0, строка: 1),
    (id: "c", подпись: "Готово?", форма: "ромб",        колонка: 0, строка: 2),
    (id: "d", подпись: "Конец",  форма: "эллипс",      колонка: 0, строка: 3),
  ),
  связи: (
    (от: "a", к: "b"),
    (от: "b", к: "c"),
    (от: "c", к: "d", подпись: "да"),
  ),
))
"#;
    let docx = compile_src(source);
    let xml = read_document_xml(&docx);

    // Shape group.
    assert!(
        xml.contains("<wpg:wgp"),
        "должна быть группа wpg:wgp, нашлось:\n{xml}"
    );
    // Base preset geometries: rect (node b), diamond (node c), ellipse (a, d).
    assert!(xml.contains("prst=\"rect\""), "ожидаем rect (узел b)");
    assert!(xml.contains("prst=\"diamond\""), "ожидаем diamond (узел c)");
    assert!(xml.contains("prst=\"ellipse\""), "ожидаем ellipse (a, d)");
    // Connector arrow.
    assert!(
        xml.contains("prst=\"straightConnector1\""),
        "ожидаем straightConnector1 для рёбер"
    );
    assert!(
        xml.contains("<a:tailEnd type=\"triangle\""),
        "стрелка должна иметь треугольный наконечник"
    );
    // Node labels end up in txbxContent.
    assert!(xml.contains("Старт"), "подпись узла «Старт» не найдена");
    assert!(xml.contains("Готово?"), "подпись узла «Готово?» не найдена");
    // Edge label on the decision branch.
    assert!(xml.contains(">да<"), "подпись на ребре «да» не найдена");
}

#[test]
fn flowchart_metadata_without_our_kind_is_ignored() {
    // Arbitrary string metadata must not emit a flowchart block.
    let source = r#"
#metadata("просто строка")
Текст после.
"#;
    let docx = compile_src(source);
    let xml = read_document_xml(&docx);
    assert!(
        !xml.contains("<wpg:wgp"),
        "случайные metadata не должны порождать flowchart"
    );
    assert!(
        xml.contains("Текст после."),
        "обычный текст после metadata должен сохраниться"
    );
}
