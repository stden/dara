    #[test]
    fn table_has_correct_row_cell_count() {
        let doc = Document {
            blocks: vec![Block::Table {
                header: crate::tables::TableHeader::Present,
                borders: crate::tables::TableBorders::Visible,
                // `tables::Table` adds a column-numbering row after the header,
                // so 2 IR rows -> 3 OOXML rows (header + numbering + body).
                columns: vec![],
                rows: vec![vec![cell("A"), cell("B")], vec![cell("1"), cell("2")]],
                caption: Some(vec![Run::text("Подпись")]),
                label: None,
                number: None,
            }],
        };
        let bytes = build_docx(&doc).unwrap();
        let xml = read_part(&bytes, "word/document.xml");
        // Header + numbering row + one body row = 3 rows.
        assert_eq!(xml.matches("<w:tr>").count(), 3);
        // 3 rows * 2 columns = 6 cells.
        assert_eq!(xml.matches("<w:tc>").count(), 6);
        // The new renderer uses the unified TableCell style (the header is styled
        // bold via run formatting rather than via paragraph style).
        assert!(xml.contains("<w:pStyle w:val=\"TableCell\"/>"));
    }

    #[test]
    fn table_header_repeats_and_rows_do_not_split() {
        let doc = Document {
            blocks: vec![Block::Table {
                header: crate::tables::TableHeader::Present,
                borders: crate::tables::TableBorders::Visible,
                columns: vec![],
                rows: vec![vec![cell("A"), cell("B")], vec![cell("1"), cell("2")]],
                caption: None,
                label: None,
                number: None,
            }],
        };
        let bytes = build_docx(&doc).unwrap();
        let xml = read_part(&bytes, "word/document.xml");

        // The tables module uses cantSplit for every row and tblHeader
        // for a repeating header across page breaks.
        assert!(
            xml.contains("<w:cantSplit/>"),
            "каждая строка таблицы должна запрещать разрыв между страницами: {xml}"
        );
        // 3 rows (header + numbering + body) -> 3 cantSplit elements.
        assert_eq!(
            xml.matches("<w:cantSplit/>").count(),
            3,
            "каждая строка таблицы должна иметь cantSplit: {xml}"
        );
        assert!(
            xml.contains("<w:tblHeader/>"),
            "первая строка таблицы должна повторяться на новой странице: {xml}"
        );
    }

    #[test]
    fn numeric_table_cells_are_nonbreaking_and_nowrap() {
        let doc = Document {
            blocks: vec![Block::Table {
                header: crate::tables::TableHeader::Absent,
                borders: crate::tables::TableBorders::Visible,
                columns: vec![],
                rows: vec![vec![cell("Москва"), cell("10 396")]],
                caption: None,
                label: None,
                number: None,
            }],
        };
        let bytes = build_docx(&doc).unwrap();
        let xml = read_part(&bytes, "word/document.xml");

        assert!(
            xml.contains("10\u{00A0}396"),
            "разрядный пробел в числе должен стать неразрывным: {xml}"
        );
        assert_eq!(
            xml.matches("<w:noWrap/>").count(),
            1,
            "только числовая ячейка должна запрещать перенос: {xml}"
        );
    }

    #[test]
    fn table_cells_use_compact_margins() {
        let doc = Document {
            blocks: vec![Block::Table {
                header: crate::tables::TableHeader::Present,
                borders: crate::tables::TableBorders::Visible,
                columns: vec![],
                rows: vec![vec![cell("A"), cell("B")], vec![cell("1"), cell("2")]],
                caption: None,
                label: None,
                number: None,
            }],
        };
        let bytes = build_docx(&doc).unwrap();
        let xml = read_part(&bytes, "word/document.xml");

        assert!(
            xml.contains("<w:tblCellMar>"),
            "таблица должна задавать компактные внутренние поля ячеек: {xml}"
        );
        assert!(
            xml.contains("<w:left w:w=\"60\" w:type=\"dxa\"/>")
                && xml.contains("<w:right w:w=\"60\" w:type=\"dxa\"/>"),
            "горизонтальные поля ячеек должны быть компактными: {xml}"
        );
    }

    #[test]
    fn table_columns_follow_content_widths() {
        let doc = Document {
            blocks: vec![Block::Table {
                header: crate::tables::TableHeader::Present,
                borders: crate::tables::TableBorders::Visible,
                columns: vec![],
                rows: vec![
                    vec![cell("N"), cell("Наименование показателя")],
                    vec![
                        cell("1"),
                        cell("Количество дорожно-транспортных происшествий"),
                    ],
                ],
                caption: None,
                label: None,
                number: None,
            }],
        };
        let bytes = build_docx(&doc).unwrap();
        let xml = read_part(&bytes, "word/document.xml");
        let widths = grid_col_widths(&xml);
        assert_eq!(widths.len(), 2);
        assert!(
            widths[1] > widths[0],
            "длинная текстовая колонка должна быть шире короткой: {widths:?}"
        );
        // Auto columns: the sum equals natural widths (<= PORTRAIT_USABLE);
        // the exact sum depends on text lengths rather than the full page width.
        assert!(
            widths.iter().sum::<u32>() <= crate::tables::PORTRAIT_USABLE,
            "сумма ширин не должна превышать ширину текстового поля: {widths:?}"
        );
    }

    #[test]
    fn wide_table_emits_landscape_section() {
        let doc = Document {
            blocks: vec![Block::Table {
                header: crate::tables::TableHeader::Present,
                borders: crate::tables::TableBorders::Visible,
                columns: vec![crate::tables::ColSpec::Fixed(2000); 8],
                rows: vec![vec![cell("A"); 8], vec![cell("1"); 8]],
                caption: None,
                label: None,
                number: None,
            }],
        };

        let bytes = build_docx(&doc).unwrap();
        let xml = read_part(&bytes, "word/document.xml");

        assert!(
            xml.contains("<w:pgSz w:w=\"16838\" w:h=\"11906\" w:orient=\"landscape\"/>"),
            "широкая таблица должна получать альбомную секцию: {xml}"
        );
        assert!(
            xml.contains(
                "<w:pgMar w:top=\"1701\" w:right=\"1134\" w:bottom=\"567\" w:left=\"1134\""
            ),
            "поля альбомной секции должны быть повернуты вместе со страницей: {xml}"
        );
        assert!(
            xml.matches("<w:sectPr>").count() >= 3,
            "нужны секции до таблицы, после таблицы и финальная: {xml}"
        );
        assert_eq!(
            xml.matches("<w:titlePg/>").count(),
            1,
            "пустой подвал титульного листа должен задаваться только один раз: {xml}"
        );
    }

    #[test]
    fn hidden_grid_on_title_page_uses_single_line_spacing() {
        let doc = Document {
            blocks: vec![Block::Table {
                header: crate::tables::TableHeader::Absent,
                borders: crate::tables::TableBorders::Hidden,
                columns: vec![crate::tables::ColSpec::Fixed(3000)],
                rows: vec![vec![cell("Title")]],
                caption: None,
                label: None,
                number: None,
            }],
        };
        let bytes = build_docx(&doc).unwrap();
        let xml = read_part(&bytes, "word/document.xml");
        assert!(
            xml.contains("w:line=\"240\""),
            "expected single spacing: {xml}"
        );
    }
