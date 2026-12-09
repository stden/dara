/// Совместимая обёртка: сборка без проходом нумерации (тесты, простые случаи).
pub fn build_docx(doc: &Document) -> Result<Vec<u8>> {
    build_docx_with_state(doc, &NumberingState::default())
}

/// Сборка с метаданными (использует `lib::compile`). Тесты могут вызывать
/// `build_docx_with_state`, чтобы не тащить пустой `DocMetadata`.
///
/// `layout` — карта `label → номер страницы` из `typst::compile`.
/// `None` означает «PAGEREF выйдет с cached '1'» (понадобится F9 или
/// LibreOffice). `Some` — TOC уже содержит реальные номера; можно
/// пропустить `update_docx_fields.py` в build.sh.
pub fn build_docx_full(
    doc: &Document,
    state: &NumberingState,
    metadata: &DocMetadata,
    layout: Option<&crate::converter::LayoutInfo>,
) -> Result<Vec<u8>> {
    build_docx_inner(doc, state, metadata, layout)
}

/// Полноценная сборка с уже посчитанным `NumberingState`.
pub fn build_docx_with_state(doc: &Document, state: &NumberingState) -> Result<Vec<u8>> {
    build_docx_inner(doc, state, &DocMetadata::default(), None)
}

fn build_docx_inner(
    doc: &Document,
    state: &NumberingState,
    metadata: &DocMetadata,
    layout: Option<&crate::converter::LayoutInfo>,
) -> Result<Vec<u8>> {
    // TOC собираем тут, а не лениво в `write_toc`, потому что Builder читает
    // запись отдельно от документа (и поскольку оглавление обычно стоит
    // *перед* основными главами, к моменту его рендеринга остальные блоки
    // ещё не пройдены).
    let toc_entries = collect_toc_entries(doc, state, layout);
    let mut b = Builder::new(state, toc_entries);
    let body_xml = build_document_xml(doc, &mut b);

    let mut buf = Vec::<u8>::new();
    {
        let mut zip = ZipWriter::new(Cursor::new(&mut buf));
        let opts =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let stored_opts =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);

        write_part(&mut zip, "[Content_Types].xml", CONTENT_TYPES, opts)?;
        write_part(&mut zip, "_rels/.rels", ROOT_RELS, opts)?;
        write_part(
            &mut zip,
            "word/_rels/document.xml.rels",
            &doc_rels(&b),
            opts,
        )?;
        write_part(&mut zip, "word/styles.xml", STYLES_XML, opts)?;
        write_part(&mut zip, "word/numbering.xml", NUMBERING_XML, opts)?;
        write_part(&mut zip, "word/settings.xml", SETTINGS_XML, opts)?;
        write_part(&mut zip, "word/header1.xml", HEADER_XML, opts)?;
        write_part(&mut zip, "word/header2.xml", HEADER_XML, opts)?;
        write_part(&mut zip, "word/footer1.xml", FOOTER_XML, opts)?;
        // footer2.xml — пустой подвал для титульного листа.
        // На титуле номер страницы не
        // печатается, хотя сам лист входит в общий счёт. Для этого в
        // sectPr добавлен <w:titlePg/> + footerReference w:type="first".
        write_part(&mut zip, "word/footer2.xml", FOOTER_FIRST_XML, opts)?;
        write_part(&mut zip, "word/document.xml", &body_xml, opts)?;
        write_part(
            &mut zip,
            "docProps/core.xml",
            &core_props_xml(metadata),
            opts,
        )?;
        write_part(&mut zip, "docProps/app.xml", APP_PROPS_XML, opts)?;

        for entry in &b.media {
            let media_opts = media_file_options(&entry.filename, opts, stored_opts);
            zip.start_file(format!("word/media/{}", entry.filename), media_opts)?;
            std::io::Write::write_all(&mut zip, &entry.bytes)?;
        }

        zip.finish()?;
    }
    Ok(buf)
}

fn media_file_options(
    filename: &str,
    deflated: SimpleFileOptions,
    stored: SimpleFileOptions,
) -> SimpleFileOptions {
    let ext = filename
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase());
    match ext.as_deref() {
        Some("png" | "jpg" | "jpeg" | "gif") => stored,
        _ => deflated,
    }
}

fn write_part<W: std::io::Write + std::io::Seek>(
    zip: &mut ZipWriter<W>,
    name: &str,
    data: &str,
    opts: SimpleFileOptions,
) -> Result<()> {
    zip.start_file(name, opts)?;
    std::io::Write::write_all(zip, data.as_bytes())?;
    Ok(())
}

// ─── document.xml ────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy)]
enum SectionOrientation {
    Portrait,
    Landscape,
}

fn section_properties_xml(orientation: SectionOrientation, title_page: bool) -> String {
    let mut s = String::from(
        "<w:sectPr>\
         <w:headerReference w:type=\"default\" r:id=\"rIdHeader\"/>\
         <w:headerReference w:type=\"first\" r:id=\"rIdHeaderFirst\"/>\
         <w:footerReference w:type=\"default\" r:id=\"rIdFooter\"/>\
         <w:footerReference w:type=\"first\" r:id=\"rIdFooterFirst\"/>",
    );
    match orientation {
        SectionOrientation::Portrait => s.push_str(
            "<w:pgSz w:w=\"11906\" w:h=\"16838\"/>\
             <w:pgMar w:top=\"1134\" w:right=\"567\" w:bottom=\"1134\" w:left=\"1701\" \
               w:header=\"0\" w:footer=\"680\" w:gutter=\"0\"/>",
        ),
        SectionOrientation::Landscape => s.push_str(
            // В альбомной секции Word хранит поля в координатах
            // повернутого листа: левое/правое поля становятся верхним
            // и нижним значениями pgMar.
            "<w:pgSz w:w=\"16838\" w:h=\"11906\" w:orient=\"landscape\"/>\
             <w:pgMar w:top=\"1701\" w:right=\"1134\" w:bottom=\"567\" w:left=\"1134\" \
               w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/>",
        ),
    }
    s.push_str("<w:cols w:space=\"708\"/>");
    if title_page {
        s.push_str("<w:titlePg/>");
    }
    s.push_str("<w:docGrid w:linePitch=\"360\"/></w:sectPr>");
    s
}

fn write_section_break(s: &mut String, b: &mut Builder, orientation: SectionOrientation) {
    let title_page = !b.has_section_breaks && matches!(orientation, SectionOrientation::Portrait);
    b.has_section_breaks = true;
    s.push_str("<w:p><w:pPr>");
    s.push_str(&section_properties_xml(orientation, title_page));
    s.push_str("</w:pPr></w:p>");
}

fn build_document_xml(doc: &Document, b: &mut Builder) -> String {
    let mut s = String::new();
    s.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>");
    s.push_str("<w:document");
    s.push_str(DOC_XMLNS);
    s.push('>');
    s.push_str("<w:body>");

    for block in &doc.blocks {
        write_block(&mut s, block, b);
    }

    // Финальный sectPr — A4 и поля (верх 20 мм, правое 10 мм,
    // низ 20 мм, левое 30 мм). Пустые headerReference сохраняют расстояние
    // до верхнего колонтитула после пересчёта в Word/LibreOffice, как печатных документах. `footerReference w:type="default"` → нумерация страниц
    // через PAGE-поле в footer1.xml.
    // `footerReference w:type="first"` + `titlePg` → пустой footer2.xml на
    // первой странице (на титуле номер не печатается).
    // Порядок child-элементов sectPr фиксирован (CT_SectPr):
    // headerReference → footerReference → pgSz → pgMar → cols → titlePg
    // → docGrid.
    s.push_str(&section_properties_xml(
        SectionOrientation::Portrait,
        !b.has_section_breaks,
    ));
    s.push_str("</w:body></w:document>");
    s
}
