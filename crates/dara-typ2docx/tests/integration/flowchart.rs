// Блок-схема Typst → нативные шейпы Word.
//
// Сценарий: маленький документ с двумя узлами и одной связью, обёрнутый
// в `#figure(..., caption: [...], kind: image)`, должен дать в
// `word/document.xml`:
//  * `<wpg:wgp ...>` группу;
//  * пресет-геометрии узлов (`prst="rect"`, `prst="diamond"`);
//  * соединительную линию `straightConnector1` со стрелкой;
//  * подпись «Рисунок 1 – …» (через обычный figure-кэпшен).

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

    // Группа шейпов.
    assert!(
        xml.contains("<wpg:wgp"),
        "должна быть группа wpg:wgp, нашлось:\n{xml}"
    );
    // Базовые пресет-геометрии: rect (узел b), diamond (узел c), ellipse (a, d).
    assert!(xml.contains("prst=\"rect\""), "ожидаем rect (узел b)");
    assert!(xml.contains("prst=\"diamond\""), "ожидаем diamond (узел c)");
    assert!(xml.contains("prst=\"ellipse\""), "ожидаем ellipse (a, d)");
    // Стрелка-коннектор.
    assert!(
        xml.contains("prst=\"straightConnector1\""),
        "ожидаем straightConnector1 для рёбер"
    );
    assert!(
        xml.contains("<a:tailEnd type=\"triangle\""),
        "стрелка должна иметь треугольный наконечник"
    );
    // Подписи узлов попали в txbxContent.
    assert!(xml.contains("Старт"), "подпись узла «Старт» не найдена");
    assert!(xml.contains("Готово?"), "подпись узла «Готово?» не найдена");
    // Подпись на ребре «да».
    assert!(xml.contains(">да<"), "подпись на ребре «да» не найдена");
}

#[test]
fn flowchart_metadata_without_our_kind_is_ignored() {
    // `metadata("просто строка")` не должна порождать flowchart-блок.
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
