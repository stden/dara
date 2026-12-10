fn write_block(s: &mut String, block: &Block, b: &mut Builder) {
    match block {
        Block::Heading {
            level,
            runs,
            label,
            numbered,
        } => write_heading(s, *level, runs, label.as_deref(), *numbered, b),
        Block::Paragraph { runs, align } => write_paragraph(s, runs, None, *align, b),
        Block::Equation {
            math,
            label,
            number,
        } => {
            // Use the IR number assigned by `numbering::assign_numbers` so even
            // unlabeled display equations receive paired right-hand `(N.M)` numbering.
            write_equation(s, math, label.as_deref(), number.clone(), b);
        }
        Block::List { kind, items } => write_list_at(s, *kind, items, 0, b),
        Block::Table {
            header,
            borders,
            columns,
            rows,
            caption,
            label,
            number,
        } => {
            // Table number comes from `numbering::assign_numbers`; empty string suppresses
            // "continued/end of table" labels in `to_docx_xml` (guarded in `tables/model.rs`).
            let number_str = number.clone().unwrap_or_default();
            let table = build_table_model(*header, *borders, columns, rows, &number_str);
            let needs_landscape = table.needs_landscape();
            if needs_landscape {
                write_section_break(s, b, SectionOrientation::Portrait);
            }
            if let Some(c) = caption {
                let prefix = if number_str.is_empty() {
                    "Таблица".to_string()
                } else {
                    format!("Таблица {number_str}")
                };
                write_caption(s, &prefix, c, label.as_deref(), b);
            }
            write_table(s, &table, b);
            if needs_landscape {
                write_section_break(s, b, SectionOrientation::Landscape);
            }
        }
        Block::Figure {
            caption,
            body,
            label,
            number,
        } => {
            for inner in body {
                if let Block::Image {
                    source_path,
                    bytes,
                    extension,
                    alt,
                } = inner
                {
                    write_image_paragraph(s, source_path, bytes, extension, alt.as_deref(), b);
                } else {
                    write_block(s, inner, b);
                }
            }
            if let Some(c) = caption {
                let prefix = match number {
                    Some(n) => format!("Рисунок {n}"),
                    None => "Рисунок".to_string(),
                };
                write_caption(s, &prefix, c, label.as_deref(), b);
            }
        }
        Block::Image {
            source_path,
            bytes,
            extension,
            alt,
        } => {
            write_image_paragraph(s, source_path, bytes, extension, alt.as_deref(), b);
        }
        Block::PageBreak => {
            s.push_str("<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>");
            if b.on_title_page {
                b.on_title_page = false;
            }
        }
        Block::HorizontalRule => write_horizontal_rule(s, b),
        Block::BibItem(entry) => write_bibitem(s, entry, b),
        Block::Toc { title_runs, depth } => write_toc(s, title_runs, *depth, b),
        Block::Flowchart(spec) => write_flowchart(s, spec, b),
    }
}

/// Emit a native DrawingML flowchart shape group using unique `wp:docPr` IDs
/// allocated from the shared `drawing_id` counter.
fn write_flowchart(s: &mut String, spec: &crate::ir::FlowchartSpec, b: &mut Builder) {
    let seed = b.next_drawing();
    let (xml, used) = crate::flowchart::emit_flowchart_paragraph(spec, seed.0.get());
    for _ in 1..used {
        let _ = b.next_drawing();
    }
    s.push_str(&xml);
}

fn write_horizontal_rule(s: &mut String, b: &Builder) {
    let line = if b.on_title_page { "240" } else { "360" };
    let first_line = if b.on_title_page { "0" } else { "709" };
    let _ = write!(
        s,
        // OOXML schema (CT_PPr) requires `pBdr` before `spacing` and `ind`.
        "<w:p><w:pPr><w:pStyle w:val=\"Normal\"/>\
         <w:pBdr><w:bottom w:val=\"single\" w:sz=\"12\" w:space=\"1\" w:color=\"auto\"/></w:pBdr>\
         <w:spacing w:before=\"0\" w:after=\"0\" w:line=\"{line}\" w:lineRule=\"auto\"/>\
         <w:ind w:firstLine=\"{first_line}\"/>\
         </w:pPr></w:p>"
    );
}
