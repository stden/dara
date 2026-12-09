impl Table {
    /// Служебная строка номеров столбцов «1 2 3 …».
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

    /// Оценка высоты строки в twips по ширинам столбцов.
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

    /// Делит таблицу на части по бюджету высоты страницы. Каждая часть
    /// начинается с шапки и строки номеров столбцов.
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
        if !current.is_empty() || parts.is_empty() {
            let kind = if parts.is_empty() {
                TablePartKind::First
            } else {
                TablePartKind::Continuation
            };
            parts.push(TablePart {
                rows: current,
                kind,
            });
        }

        // Собираем строки каждой части: шапка/номера спереди.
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

    /// true — таблицу нужно выводить в альбомной ориентации.
    ///
    /// Дробные (`Fraction`) и `Auto` столбцы сжимаемы: текст в них
    /// переносится, поэтому такая таблица помещается в портретный лист
    /// уплотнением. Альбомная нужна, когда столбцов столько, что каждый
    /// перестаёт быть читаемым в портретной ширине, либо когда сумма
    /// фиксированных столбцов сама по себе не помещается в портрет.
    pub fn needs_landscape(&self) -> bool {
        /// Больше скольких столбцов таблица не остаётся читаемой в портрете.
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

    /// Генерирует OOXML-разметку таблицы. `render_cell` рисует абзацы
    /// одной ячейки; второй аргумент — `keep_next`: для всех строк
    /// части, кроме последней, замыкание обязано добавить `<w:keepNext/>`
    /// в `w:pPr`, чтобы часть не разрывалась между страницами. Длинная
    /// таблица выводится несколькими `w:tbl` с подписью «Окончание
    /// табл. X.Y» между частями.
    pub fn to_docx_xml(
        &self,
        usable: u32,
        render_cell: &mut impl FnMut(&Cell, bool) -> String,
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
                // Подпись продолжения — стиль Caption, как у обычной подписи.
                // Пропускаем для ненумерованных таблиц (number == ""),
                // чтобы не выводить «Окончание табл. » без номера.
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

    /// Один `w:tbl` из набора строк.
    fn write_tbl(
        &self,
        s: &mut String,
        rows: &[Row],
        widths: &[u32],
        render_cell: &mut impl FnMut(&Cell, bool) -> String,
    ) {
        // Порядок дочерних элементов tblPr фиксирован CT_TblPrBase:
        // tblW (#6) → tblBorders (#10) → tblLayout (#12) →
        // tblCellMar (#13). Microsoft365
        // OpenXML валидатор отвергает обратный порядок
        // (Sch_UnexpectedElementContent).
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
            // cantSplit — сама строка не рвётся между страницами.
            // keepNext на всех строках, кроме последней, удерживает
            // строки части вместе: Word целиком переносит часть на
            // следующую страницу, если она не помещается.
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
