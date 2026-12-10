fn build_table_model(
    header: crate::tables::TableHeader,
    borders: crate::tables::TableBorders,
    columns: &[crate::tables::ColSpec],
    rows: &[Vec<TableCell>],
    number: &str,
) -> crate::tables::Table {
    use crate::tables::{Cell, Row, Table, TableRowKind};

    let to_rows = |slice: &[Vec<TableCell>], kind: TableRowKind| -> Vec<Row> {
        slice
            .iter()
            .map(|r| Row {
                cells: r
                    .iter()
                    .map(|c| Cell {
                        runs: c.runs.clone(),
                        align: c.align,
                    })
                    .collect(),
                kind,
            })
            .collect()
    };

    let (header_rows, body) = if header.is_present() && !rows.is_empty() {
        (
            to_rows(&rows[..1], TableRowKind::Header),
            to_rows(&rows[1..], TableRowKind::Body),
        )
    } else {
        (Vec::new(), to_rows(rows, TableRowKind::Body))
    };

    // Если спецификации столбцов не заданы (пустой срез), используем Auto
    // по числу столбцов в первой строке.
    let cols_owned: Vec<crate::tables::ColSpec>;
    let effective_columns: &[crate::tables::ColSpec] = if columns.is_empty() {
        let n = rows.first().map(Vec::len).unwrap_or(1).max(1);
        cols_owned = vec![crate::tables::ColSpec::Auto; n];
        &cols_owned
    } else {
        columns
    };

    Table {
        number: number.to_string(),
        columns: effective_columns.to_vec(),
        header: header_rows,
        body,
        borders,
    }
}

fn write_table(s: &mut String, table: &crate::tables::Table, b: &mut Builder) {
    use crate::tables::{Cell, TableBorders};

    // Рендерер ячейки: абзац стиля TableCell с выравниванием ячейки.
    // Замыкание FnMut держит &mut Builder для write_runs; to_docx_xml
    // вызывает его строго последовательно. Флаг keep_next добавляет
    // <w:keepNext/> сразу после w:pStyle (порядок CT_PPr: pStyle →
    // keepNext → … → jc), чтобы строки части таблицы не разрывались.
    let layout_grid = table.borders == TableBorders::Hidden;
    let title_page_layout = b.on_title_page && layout_grid;
    let mut render_cell = |cell: &Cell, keep_next: bool| -> String {
        let numeric = is_numeric_cell(cell);
        let style = if layout_grid { "Normal" } else { "TableCell" };
        let mut cs = format!("<w:p><w:pPr><w:pStyle w:val=\"{style}\"/>");
        if keep_next && !layout_grid {
            cs.push_str("<w:keepNext/>");
        }
        if layout_grid {
            let line = if title_page_layout { "240" } else { "360" };
            cs.push_str(
                &format!(
                    "<w:spacing w:before=\"0\" w:after=\"0\" w:line=\"{line}\" w:lineRule=\"auto\"/>\
                     <w:ind w:firstLine=\"0\"/>"
                ),
            );
        }
        write_alignment(&mut cs, cell.align);
        cs.push_str("</w:pPr>");
        if numeric {
            let runs = nonbreaking_numeric_runs(&cell.runs);
            write_runs(&mut cs, &runs, b);
        } else {
            write_runs(&mut cs, &cell.runs, b);
        }
        cs.push_str("</w:p>");
        cs
    };

    let xml = table.to_docx_xml(crate::tables::PORTRAIT_USABLE, &mut render_cell);
    s.push_str(&xml);
}

fn is_numeric_cell(cell: &crate::tables::Cell) -> bool {
    let mut text = String::new();
    collect_cell_text(&cell.runs, &mut text);
    let trimmed = text.trim();
    !trimmed.is_empty()
        && trimmed.chars().any(|c| c.is_ascii_digit())
        && trimmed.chars().all(is_numeric_cell_char)
}

fn collect_cell_text(runs: &[Run], out: &mut String) {
    for run in runs {
        match run {
            Run::Text { text, .. } | Run::Code(text) => out.push_str(text),
            Run::LineBreak => out.push(' '),
            Run::Hyperlink { body, .. } => collect_cell_text(body, out),
            _ => {}
        }
    }
}

fn is_numeric_cell_char(c: char) -> bool {
    c.is_ascii_digit()
        || c.is_whitespace()
        || matches!(
            c,
            '\u{00A0}' | '\u{202F}' | ',' | '.' | '%' | '+' | '-' | '−' | '–' | '(' | ')'
        )
}

fn nonbreaking_numeric_runs(runs: &[Run]) -> Vec<Run> {
    runs.iter().map(nonbreaking_numeric_run).collect()
}

fn nonbreaking_numeric_run(run: &Run) -> Run {
    match run {
        Run::Text { text, style, size } => Run::Text {
            text: text.replace(' ', "\u{00A0}"),
            style: *style,
            size: *size,
        },
        Run::Code(text) => Run::Code(text.replace(' ', "\u{00A0}")),
        Run::Hyperlink { url, body } => Run::Hyperlink {
            url: url.clone(),
            body: nonbreaking_numeric_runs(body),
        },
        other => other.clone(),
    }
}

fn write_image_paragraph(
    s: &mut String,
    source_path: &str,
    bytes: &[u8],
    extension: &str,
    alt: Option<&str>,
    b: &mut Builder,
) {
    if bytes.is_empty() {
        let placeholder = alt.unwrap_or("[изображение]");
        write_paragraph(
            s,
            &[Run::italic(placeholder.to_string())],
            Some("FigureBody"),
            Align::Center,
            b,
        );
        return;
    }
    let rid = b.add_media(source_path, extension, bytes.to_vec());
    let drawing_id = b.next_drawing();
    let (cx, cy) = image_extent_emu(extension, bytes);
    let alt_safe = alt.map(escape_xml_attr).unwrap_or_default();

    s.push_str("<w:p><w:pPr><w:pStyle w:val=\"FigureBody\"/>");
    write_alignment(s, Align::Center);
    s.push_str("</w:pPr>");
    s.push_str("<w:r>");
    let _ = write!(
        s,
        "<w:drawing>\
         <wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\">\
           <wp:extent cx=\"{cx}\" cy=\"{cy}\"/>\
           <wp:effectExtent l=\"0\" t=\"0\" r=\"0\" b=\"0\"/>\
           <wp:docPr id=\"{drawing_id}\" name=\"Picture {drawing_id}\" descr=\"{alt_safe}\"/>\
           <wp:cNvGraphicFramePr><a:graphicFrameLocks xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" noChangeAspect=\"1\"/></wp:cNvGraphicFramePr>\
           <a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\">\
             <a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\
               <pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\
                 <pic:nvPicPr>\
                   <pic:cNvPr id=\"{drawing_id}\" name=\"Picture {drawing_id}\" descr=\"{alt_safe}\"/>\
                   <pic:cNvPicPr/>\
                 </pic:nvPicPr>\
                 <pic:blipFill>\
                   <a:blip r:embed=\"{rid}\"/>\
                   <a:stretch><a:fillRect/></a:stretch>\
                 </pic:blipFill>\
                 <pic:spPr>\
                   <a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm>\
                   <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>\
                 </pic:spPr>\
               </pic:pic>\
             </a:graphicData>\
           </a:graphic>\
         </wp:inline>\
         </w:drawing>"
    );
    s.push_str("</w:r></w:p>");
}

fn image_extent_emu(extension: &str, bytes: &[u8]) -> (i64, i64) {
    if let Some((width, height)) = image_dimensions(extension, bytes) {
        let mut cx = IMAGE_MAX_WIDTH_EMU;
        let mut cy = (cx * i64::from(height) / i64::from(width)).max(1);
        if cy > IMAGE_MAX_HEIGHT_EMU {
            cy = IMAGE_MAX_HEIGHT_EMU;
            cx = (cy * i64::from(width) / i64::from(height)).max(1);
        }
        return (cx, cy);
    }
    (DEFAULT_IMAGE_WIDTH_EMU, DEFAULT_IMAGE_HEIGHT_EMU)
}

fn image_dimensions(extension: &str, bytes: &[u8]) -> Option<(u32, u32)> {
    if extension
        .trim_start_matches('.')
        .eq_ignore_ascii_case("png")
    {
        return png_dimensions(bytes);
    }
    None
}

fn png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let png_signature = b"\x89PNG\r\n\x1a\n";
    if bytes.len() < 24 || &bytes[..8] != png_signature || &bytes[12..16] != b"IHDR" {
        return None;
    }

    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    if width == 0 || height == 0 {
        return None;
    }
    Some((width, height))
}
