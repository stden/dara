impl Table {
    /// Column numbering row `1 2 3 ...`.
    pub fn numbering_row(&self) -> Row {
        debug_assert!(
            !self.columns.is_empty(),
            "numbering_row: columns must be non-empty"
        );
        let cells = (1..=self.columns.len())
            .map(|i| Cell {
                runs: vec![Run::text(i.to_string())],
                align: Align::Center,
            })
            .collect();
        Row {
            cells,
            kind: TableRowKind::Numbering,
        }
    }

    /// Estimate row height in twips from wrapped character counts per column width.
    fn row_height(&self, row: &Row, widths: &[u32]) -> u32 {
        let lines = row
            .cells
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let col_w = widths.get(i).copied().unwrap_or(MIN_COL).max(MIN_COL);
                let per_line = (col_w / CHAR_TWIPS).max(1) as usize;
                cell_text_len(c).div_ceil(per_line).max(1)
            })
            .max()
            .unwrap_or(1) as u32;
        lines * LINE_TWIPS
    }

    /// Split table into page-sized chunks; each chunk repeats headers and numbering row.
    pub fn split_into_parts(&self, widths: &[u32]) -> Vec<TablePart> {
        let has_header = !self.header.is_empty();
        let numbering = has_header.then(|| self.numbering_row());
        let header_h: u32 = self.header.iter().map(|r| self.row_height(r, widths)).sum();
        let numbering_h = numbering
            .as_ref()
            .map(|row| self.row_height(row, widths))
            .unwrap_or(0);

        let mut parts: Vec<TablePart> = Vec::new();
        let mut current: Vec<Row> = Vec::new();
        let mut used = header_h + numbering_h;
        let prefix_h = header_h + numbering_h;

        for body_row in &self.body {
            let h = self.row_height(body_row, widths);
            if !current.is_empty() && used + h > PAGE_BUDGET {
                let kind = if parts.is_empty() {
                    TablePartKind::First
                } else {
                    TablePartKind::Continuation
                };
                parts.push(TablePart {
                    rows: std::mem::take(&mut current),
                    kind,
                });
                used = prefix_h + h;
            } else {
                used += h;
            }
            current.push(body_row.clone());
        }
        let kind = if parts.is_empty() {
            TablePartKind::First
        } else {
            TablePartKind::Continuation
        };
        parts.push(TablePart {
            rows: current,
            kind,
        });

        // Prepend header and column-numbering rows to each chunk.
        for part in parts.iter_mut() {
            let mut full = Vec::new();
            full.extend(self.header.iter().cloned().map(|mut row| {
                row.kind = TableRowKind::Header;
                row
            }));
            if let Some(row) = &numbering {
                full.push(row.clone());
            }
            full.append(&mut part.rows);
            part.rows = full;
        }
        parts
    }

    /// Return `true` when the table should render in landscape orientation (either
    /// more than 6 columns or fixed column widths exceed `PORTRAIT_USABLE`).
    pub fn needs_landscape(&self) -> bool {
        /// Column count threshold above which portrait layout becomes too narrow.
        const MAX_PORTRAIT_COLUMNS: usize = 6;
        let fixed_sum: u32 = self
            .columns
            .iter()
            .filter_map(|c| match c {
                ColSpec::Fixed(w) => Some(*w),
                _ => None,
            })
            .sum();
        self.columns.len() > MAX_PORTRAIT_COLUMNS || fixed_sum > PORTRAIT_USABLE
    }

    /// Render OOXML `<w:tbl>` fragments. `render_cell(cell, keep_next)` emits cell paragraphs;
    /// when `keep_next` is true (all rows except the last of a chunk), callers must emit
    /// `<w:keepNext/>` in `w:pPr` so table chunks stay together across page breaks.
    pub fn to_docx_xml(
        &self,
        usable: u32,
        render_cell: &mut dyn FnMut(&Cell, bool) -> String,
    ) -> String {
        let usable = if self.needs_landscape() {
            LANDSCAPE_USABLE
        } else {
            usable
        };
        let widths = resolve_widths(&self.columns, usable, &self.header, &self.body);
        let parts = self.split_into_parts(&widths);
        let mut s = String::new();
        for part in &parts {
            if part.kind == TablePartKind::Continuation && !self.number.is_empty() {
                // Continuation caption using `Caption` style; skipped when `number` is empty.
                s.push_str(&format!(
                    "<w:p><w:pPr><w:pStyle w:val=\"Caption\"/><w:keepNext/></w:pPr>\
                     <w:r><w:t xml:space=\"preserve\">Окончание табл. {}</w:t></w:r></w:p>",
                    escape(&self.number)
                ));
            }
            self.write_tbl(&mut s, &part.rows, &widths, render_cell);
        }
        s
    }

    /// Emit one `<w:tbl>` element for a single table chunk.
    fn write_tbl(
        &self,
        s: &mut String,
        rows: &[Row],
        widths: &[u32],
        render_cell: &mut dyn FnMut(&Cell, bool) -> String,
    ) {
        // OOXML `CT_TblPrBase` requires strict order: tblW -> tblBorders -> tblLayout -> tblCellMar.
        let table_width: u32 = widths.iter().sum();
        s.push_str(&format!(
            "<w:tbl><w:tblPr><w:tblW w:w=\"{table_width}\" w:type=\"dxa\"/>"
        ));
        let border = self.borders.ooxml_value();
        s.push_str(&format!(
            "<w:tblBorders>\
             <w:top w:val=\"{b}\" w:sz=\"4\" w:space=\"0\" w:color=\"auto\"/>\
             <w:left w:val=\"{b}\" w:sz=\"4\" w:space=\"0\" w:color=\"auto\"/>\
             <w:bottom w:val=\"{b}\" w:sz=\"4\" w:space=\"0\" w:color=\"auto\"/>\
             <w:right w:val=\"{b}\" w:sz=\"4\" w:space=\"0\" w:color=\"auto\"/>\
             <w:insideH w:val=\"{b}\" w:sz=\"4\" w:space=\"0\" w:color=\"auto\"/>\
             <w:insideV w:val=\"{b}\" w:sz=\"4\" w:space=\"0\" w:color=\"auto\"/>\
             </w:tblBorders>",
            b = border
        ));
        s.push_str(&format!(
            "<w:tblLayout w:type=\"fixed\"/>\
             <w:tblCellMar>\
             <w:top w:w=\"0\" w:type=\"dxa\"/>\
             <w:left w:w=\"{m}\" w:type=\"dxa\"/>\
             <w:bottom w:w=\"0\" w:type=\"dxa\"/>\
             <w:right w:w=\"{m}\" w:type=\"dxa\"/>\
             </w:tblCellMar>\
             </w:tblPr>",
            m = TABLE_CELL_HORIZONTAL_MARGIN
        ));
        s.push_str("<w:tblGrid>");
        for w in widths {
            s.push_str(&format!("<w:gridCol w:w=\"{w}\"/>"));
        }
        s.push_str("</w:tblGrid>");
        for (row_idx, row) in rows.iter().enumerate() {
            // `cantSplit` prevents breaking inside a row; `keepNext` on all but the last
            // row keeps the whole chunk together on one page.
            let keep_next = row_idx + 1 < rows.len();
            s.push_str("<w:tr><w:trPr><w:cantSplit/>");
            if row.kind == TableRowKind::Header {
                s.push_str("<w:tblHeader/>");
            }
            s.push_str("</w:trPr>");
            for (i, cell) in row.cells.iter().enumerate() {
                let w = widths.get(i).copied().unwrap_or(MIN_COL);
                let nowrap = if is_nowrap_cell(cell) {
                    "<w:noWrap/>"
                } else {
                    ""
                };
                s.push_str(&format!(
                    "<w:tc><w:tcPr><w:tcW w:w=\"{w}\" w:type=\"dxa\"/>{nowrap}</w:tcPr>{}</w:tc>",
                    render_cell(cell, keep_next)
                ));
            }
            s.push_str("</w:tr>");
        }
        s.push_str("</w:tbl>");
    }
}

fn is_nowrap_cell(cell: &Cell) -> bool {
    let mut text = String::new();
    for run in &cell.runs {
        match run {
            Run::Text { text: t, .. } | Run::Code(t) => text.push_str(t),
            Run::LineBreak => text.push(' '),
            _ => {}
        }
    }
    let trimmed = text.trim();
    !trimmed.is_empty()
        && trimmed.chars().any(|c| c.is_ascii_digit())
        && trimmed.chars().all(is_nowrap_numeric_char)
}

fn is_nowrap_numeric_char(c: char) -> bool {
    c.is_ascii_digit()
        || c.is_whitespace()
        || matches!(
            c,
            '\u{00A0}' | '\u{202F}' | ',' | '.' | '%' | '+' | '-' | '−' | '–' | '(' | ')'
        )
}
