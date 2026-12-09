    #[test]
    fn table_has_correct_row_cell_count() {
        let doc = Document {
            blocks: vec![Block::Table {
                header: crate::tables::TableHeader::Present,
                borders: crate::tables::TableBorders::Visible,
                // tables::Table добавляет строку нумерации столбцов после шапки,
                // поэтому 2 строки IR → 3 строки в OOXML (шапка + нумерация + тело).
                columns: vec![],
                rows: vec![vec![cell("A"), cell("B")], vec![cell("1"), cell("2")]],
                caption: Some(vec![Run::text("Подпись")]),
                label: None,
                number: None,
            }],
        };
        let bytes = build_docx(&doc).unwrap();
        let xml = read_part(&bytes, "word/document.xml");
        // шапка + строка нумерации + одна строка тела = 3 строки
        assert_eq!(xml.matches("<w:tr>").count(), 3);
        // 3 строки × 2 столбца = 6 ячеек
        assert_eq!(xml.matches("<w:tc>").count(), 6);
        // Новый рендерер использует единый стиль TableCell (шапка выделяется
        // полужирным через форматирование run-ов, а не через стиль параграфа).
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

        // Модуль tables использует cantSplit для каждой строки и tblHeader
        // для повторяющейся шапки на стыках страниц.
        assert!(
            xml.contains("<w:cantSplit/>"),
            "каждая строка таблицы должна запрещать разрыв между страницами: {xml}"
        );
        // 3 строки (шапка + нумерация + тело) → 3 cantSplit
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
        // Auto-столбцы: сумма равна натуральным ширинам (≤ PORTRAIT_USABLE),
        // точная сумма зависит от длин текста, а не от полной ширины листа.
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
