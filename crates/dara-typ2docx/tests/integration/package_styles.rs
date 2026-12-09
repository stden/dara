// ── OMML namespace объявлен (без него Word не рендерит формулы) ──────────

#[test]
fn document_declares_math_namespace() {
    let docx = compile_src("текст");
    let xml = read_document_xml(&docx);
    assert!(xml.contains("xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\""));
}

// ── Базовая структура ZIP всегда корректна ───────────────────────────────

#[test]
fn docx_contains_all_required_parts() {
    let docx = compile_src("пусто");
    let zip = zip::ZipArchive::new(std::io::Cursor::new(docx)).unwrap();
    let names: Vec<String> = zip
        .file_names()
        .map(|name| name.unwrap().into_owned())
        .collect();
    for required in &[
        "[Content_Types].xml",
        "_rels/.rels",
        "word/document.xml",
        "word/styles.xml",
        "word/numbering.xml",
        "word/settings.xml",
        "word/_rels/document.xml.rels",
    ] {
        assert!(names.iter().any(|n| n == required), "нет части {required}");
    }
}

#[test]
fn docx_declares_root_and_docprops_relationships() {
    let docx = compile_src("Проверка метаданных.");
    let root_rels = read_part(&docx, "_rels/.rels");
    let content_types = read_part(&docx, "[Content_Types].xml");
    let app_props = read_part(&docx, "docProps/app.xml");

    assert!(
        root_rels.contains(
            "Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\""
        ) && root_rels.contains("Target=\"word/document.xml\""),
        "root relationships должны указывать на word/document.xml: {root_rels}"
    );
    assert!(
        root_rels.contains(
            "Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\""
        ) && root_rels.contains("Target=\"docProps/core.xml\""),
        "root relationships должны указывать на core props: {root_rels}"
    );
    assert!(
        content_types.contains("/docProps/core.xml") && content_types.contains("/docProps/app.xml"),
        "Content_Types должен объявлять docProps parts: {content_types}"
    );
    assert!(
        app_props.contains("<Application>typ2docx</Application>"),
        "app properties должны фиксировать Rust-компилятор: {app_props}"
    );
}

// ── settings.xml с updateFields=false ────────────────────────────────────

#[test]
fn settings_part_disables_update_fields_dialog() {
    let docx = compile_src("пусто");
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(docx)).unwrap();
    let mut settings = String::new();
    zip.by_name("word/settings.xml")
        .unwrap()
        .read_to_string(&mut settings)
        .unwrap();
    assert!(
        settings.contains("<w:updateFields w:val=\"false\"/>"),
        "settings.xml без updateFields=false: {settings}"
    );

    // И зарегистрирован в [Content_Types].xml + document.xml.rels.
    let mut ct = String::new();
    zip.by_name("[Content_Types].xml")
        .unwrap()
        .read_to_string(&mut ct)
        .unwrap();
    assert!(
        ct.contains("/word/settings.xml"),
        "settings.xml не в Content_Types: {ct}"
    );

    let mut rels = String::new();
    zip.by_name("word/_rels/document.xml.rels")
        .unwrap()
        .read_to_string(&mut rels)
        .unwrap();
    assert!(
        rels.contains("Target=\"settings.xml\""),
        "settings.xml не в document.xml.rels: {rels}"
    );
}

// ── Hyperlink-стиль: чёрный, без подчёркивания ───────────────────

#[test]
fn hyperlink_style_is_black_without_underline() {
    let docx = compile_src("пусто");
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(docx)).unwrap();
    let mut styles = String::new();
    zip.by_name("word/styles.xml")
        .unwrap()
        .read_to_string(&mut styles)
        .unwrap();
    let hyperlink = character_style_xml(&styles, "Hyperlink");
    // Старого синего цвета 0563C1 быть не должно.
    assert!(
        !hyperlink.contains("w:val=\"0563C1\""),
        "Hyperlink остался синим: {hyperlink}"
    );
    // single-underline быть не должно.
    assert!(
        !hyperlink.contains("<w:u w:val=\"single\"/>"),
        "Hyperlink остался с подчёркиванием: {hyperlink}"
    );
    // И явный auto/none должен присутствовать.
    assert!(hyperlink.contains("<w:color w:val=\"auto\"/>"));
    assert!(hyperlink.contains("<w:u w:val=\"none\"/>"));
}

fn character_style_xml<'a>(xml: &'a str, style_id: &str) -> &'a str {
    let needle = format!(r#"<w:style w:type="character" w:styleId="{style_id}">"#);
    let start = xml.find(&needle).expect("ожидаемый стиль не найден");
    let end = xml[start..]
        .find("</w:style>")
        .map(|offset| start + offset + "</w:style>".len())
        .expect("конец стиля не найден");
    &xml[start..end]
}
