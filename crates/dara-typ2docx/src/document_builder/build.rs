/// Compatibility wrapper without precomputed numbering (used in tests/simple cases).
pub fn build_docx(doc: &Document) -> Result<Vec<u8>> {
    build_docx_with_state(doc, &NumberingState::default())
}

/// Build `.docx` with explicit [`NumberingState`], [`DocMetadata`], and optional [`crate::converter::LayoutInfo`].
///
/// When `layout` is `None`, TOC `PAGEREF` fields emit cached `"1"`; when `Some`,
/// real page numbers are populated immediately without post-processing.
pub fn build_docx_full(
    doc: &Document,
    state: &NumberingState,
    metadata: &DocMetadata,
    layout: Option<&crate::converter::LayoutInfo>,
) -> Result<Vec<u8>> {
    build_docx_inner(doc, state, metadata, layout)
}

/// Full build using precomputed [`NumberingState`] and default metadata.
pub fn build_docx_with_state(doc: &Document, state: &NumberingState) -> Result<Vec<u8>> {
    build_docx_inner(doc, state, &DocMetadata::default(), None)
}

fn build_docx_inner(
    doc: &Document,
    state: &NumberingState,
    metadata: &DocMetadata,
    layout: Option<&crate::converter::LayoutInfo>,
) -> Result<Vec<u8>> {
    build_docx_to_writer(doc, state, metadata, layout, Cursor::new(Vec::new()))
        .map(Cursor::into_inner)
}

pub(crate) fn build_docx_to_writer<W: std::io::Write + std::io::Seek>(
    doc: &Document,
    state: &NumberingState,
    metadata: &DocMetadata,
    layout: Option<&crate::converter::LayoutInfo>,
    writer: W,
) -> Result<W> {
    // Collect TOC entries upfront because the TOC usually precedes the chapters
    // whose headings/pages are emitted later in `build_document_xml`.
    let toc_entries = collect_toc_entries(doc, state, layout);
    let mut b = Builder::new(state, toc_entries);
    let body_xml = build_document_xml(doc, &mut b);
    let doc_rels_xml = doc_rels(&b);
    let core_xml = core_props_xml(metadata);

    let mut zip = ZipWriter::new(writer);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let stored_opts =
        SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);

    // `footer2.xml` provides an empty first-page footer for `<w:titlePg/>`.
    let xml_parts: [(&str, &str); 13] = [
        ("[Content_Types].xml", CONTENT_TYPES),
        ("_rels/.rels", ROOT_RELS),
        ("word/_rels/document.xml.rels", &doc_rels_xml),
        ("word/styles.xml", STYLES_XML),
        ("word/numbering.xml", NUMBERING_XML),
        ("word/settings.xml", SETTINGS_XML),
        ("word/header1.xml", HEADER_XML),
        ("word/header2.xml", HEADER_XML),
        ("word/footer1.xml", FOOTER_XML),
        ("word/footer2.xml", FOOTER_FIRST_XML),
        ("word/document.xml", &body_xml),
        ("docProps/core.xml", &core_xml),
        ("docProps/app.xml", APP_PROPS_XML),
    ];

    for (part_name, part_xml) in xml_parts {
        write_part(&mut zip, part_name, part_xml, opts)?;
    }

    for entry in &b.media {
        let media_opts = media_file_options(&entry.filename, opts, stored_opts);
        zip.start_file(format!("word/media/{}", entry.filename), media_opts)?;
        std::io::Write::write_all(&mut zip, &entry.bytes)?;
    }

    zip.finish().map_err(anyhow::Error::from)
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
    std::io::Write::write_all(zip, data.as_bytes()).map_err(anyhow::Error::from)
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
            // Word stores landscape section margins in rotated page coordinates
            // (left/right margins become top/bottom `pgMar` attributes).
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

    // Final portrait `sectPr` (A4 with 20mm top/bottom, 30mm left, 10mm right margins);
    // child order follows `CT_SectPr`: headerReference -> footerReference -> pgSz -> pgMar -> cols -> titlePg -> docGrid.
    s.push_str(&section_properties_xml(
        SectionOrientation::Portrait,
        !b.has_section_breaks,
    ));
    s.push_str("</w:body></w:document>");
    s
}
