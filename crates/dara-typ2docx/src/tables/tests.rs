#[cfg(test)]
mod tests {
    use super::*;

    fn cell(s: &str) -> Cell {
        Cell {
            runs: vec![Run::text(s)],
            align: Align::Left,
        }
    }
    fn row(strs: &[&str]) -> Row {
        Row {
            cells: strs.iter().map(|s| cell(s)).collect(),
            kind: TableRowKind::Body,
        }
    }

    #[test]
    fn fraction_columns_split_remaining_space() {
        let cols = vec![
            ColSpec::Fixed(2000),
            ColSpec::Fraction(1.0),
            ColSpec::Fraction(1.0),
        ];
        let w = resolve_widths(&cols, PORTRAIT_USABLE, &[], &[]);
        assert_eq!(w[0], 2000);
        // (9638 − 2000) поровну между двумя fr → по 3819.
        assert_eq!(w[1], w[2]);
        assert!((w[1] as i64 - 3819).abs() <= 1);
    }

    #[test]
    fn overflow_is_scaled_down_to_usable() {
        let cols = vec![ColSpec::Fixed(8000), ColSpec::Fixed(8000)];
        let w = resolve_widths(&cols, PORTRAIT_USABLE, &[], &[]);
        assert!(w.iter().sum::<u32>() <= PORTRAIT_USABLE);
    }

    // Самая длинная ячейка столбца задаёт ширину Auto-столбца.
    #[test]
    fn auto_column_uses_content_length() {
        let cols = vec![ColSpec::Auto];
        let header = vec![row(&["длинный текст в заголовке"])];
        let body = vec![row(&["кор"])];
        let w = resolve_widths(&cols, PORTRAIT_USABLE, &header, &body);
        // «длинный текст в заголовке» = 25 знаков × 90 twips под компактный 9 pt стиль.
        assert_eq!(w[0], 25 * 90);
    }

    #[test]
    fn numbering_row_has_one_cell_per_column() {
        let t = Table {
            number: "3.1".into(),
            columns: vec![ColSpec::Auto; 3],
            header: vec![row(&["A", "B", "C"])],
            body: vec![row(&["1", "2", "3"])],
            borders: TableBorders::Visible,
        };
        let nr = t.numbering_row();
        assert_eq!(nr.kind, TableRowKind::Numbering);
        assert_eq!(nr.cells.len(), 3);
        assert_eq!(cell_text_len(&nr.cells[2]), 1); // «3»
    }

    #[test]
    fn short_table_is_one_part() {
        let t = Table {
            number: "3.1".into(),
            columns: vec![ColSpec::Auto; 2],
            header: vec![row(&["A", "B"])],
            body: vec![row(&["1", "2"]); 3],
            borders: TableBorders::Visible,
        };
        let parts = t.split_into_parts(&[3000, 3000]);
        assert_eq!(parts.len(), 1);
    }

    #[test]
    fn to_docx_xml_emits_grid_cantsplit_and_okonchanie() {
        let t = Table {
            number: "3.7".into(),
            columns: vec![ColSpec::Auto; 2],
            header: vec![row(&["A", "B"])],
            body: vec![row(&["раз", "два"]); 200],
            borders: TableBorders::Visible,
        };
        let xml = t.to_docx_xml(PORTRAIT_USABLE, &mut |cell, keep_next| {
            let kn = if keep_next { "<w:keepNext/>" } else { "" };
            format!("<w:p><w:pPr>{kn}</w:pPr>{}</w:p>", cell_text_len(cell))
        });
        assert!(xml.contains("<w:tblGrid>"));
        assert!(xml.contains("<w:cantSplit/>"));
        assert!(xml.contains("Окончание табл. 3.7"));
        // длинная таблица → несколько <w:tbl> (минимум два)
        assert!(xml.matches("<w:tbl>").count() >= 2);
    }

    #[test]
    fn keep_next_on_all_rows_except_last_of_part() {
        // Короткая таблица: одна часть, keepNext на всех строках, кроме
        // последней, удерживает её на одной странице.
        let t = Table {
            number: "3.2".into(),
            columns: vec![ColSpec::Auto; 2],
            header: vec![row(&["A", "B"])],
            body: vec![row(&["раз", "два"]); 3],
            borders: TableBorders::Visible,
        };
        let xml = t.to_docx_xml(PORTRAIT_USABLE, &mut |cell, keep_next| {
            let kn = if keep_next { "<w:keepNext/>" } else { "" };
            format!("<w:p><w:pPr>{kn}</w:pPr>{}</w:p>", cell_text_len(cell))
        });
        // Строк всего 5 (шапка + номера + 3 тела), последняя — без keepNext.
        // По 2 ячейки в строке → 8 keepNext (4 строки × 2 ячейки).
        assert_eq!(xml.matches("<w:keepNext/>").count(), 8);
        assert!(xml.matches("<w:tbl>").count() == 1);
    }

    #[test]
    fn long_table_splits_and_part2_repeats_header_before_numbering() {
        let t = Table {
            number: "3.1".into(),
            columns: vec![ColSpec::Auto; 2],
            header: vec![row(&["A", "B"])],
            body: vec![row(&["раз", "два"]); 200],
            borders: TableBorders::Visible,
        };
        let parts = t.split_into_parts(&[3000, 3000]);
        assert!(parts.len() >= 2);
        assert!(matches!(
            &parts[1].rows[0].cells[0].runs[0],
            Run::Text { text, .. } if text == "A"
        ));
        assert_eq!(parts[1].rows[1].kind, TableRowKind::Numbering);
    }

    #[test]
    fn wide_table_needs_landscape() {
        // Восемь столбцов по 2000 twips → 16000 > 9638 портретных.
        let cols = vec![ColSpec::Fixed(2000); 8];
        let t = Table {
            number: "3.1".into(),
            columns: cols,
            header: vec![row(&["a"; 8])],
            body: vec![row(&["x"; 8])],
            borders: TableBorders::Visible,
        };
        assert!(t.needs_landscape());
    }

    #[test]
    fn narrow_table_stays_portrait() {
        let t = Table {
            number: "3.3".into(),
            columns: vec![ColSpec::Fixed(2000); 3],
            header: vec![row(&["a", "b", "c"])],
            body: vec![row(&["x", "y", "z"])],
            borders: TableBorders::Visible,
        };
        assert!(!t.needs_landscape());
    }

    #[test]
    fn three_column_table_with_fraction_stays_portrait() {
        // Регрессия: Fraction-столбец сжимаем, не должен принудительно
        // переводить таблицу в альбомную ориентацию.
        let t = Table {
            number: "3.3".into(),
            columns: vec![ColSpec::Auto, ColSpec::Auto, ColSpec::Fraction(1.0)],
            header: vec![row(&["Параметр", "Значение", "Обоснование"])],
            body: vec![
                row(&["ставка", "1300", "очень длинное обоснование с подробностями"]);
                5
            ],
            borders: TableBorders::Visible,
        };
        assert!(!t.needs_landscape());
    }

    #[test]
    fn unnumbered_long_table_skips_okonchanie() {
        // Таблица без метки (number == "") не должна выводить «Окончание табл. ».
        let t = Table {
            number: "".into(),
            columns: vec![ColSpec::Auto; 2],
            header: vec![row(&["A", "B"])],
            body: vec![row(&["раз", "два"]); 200],
            borders: TableBorders::Visible,
        };
        let xml = t.to_docx_xml(PORTRAIT_USABLE, &mut |cell, _keep_next| {
            format!("<w:p>{}</w:p>", cell_text_len(cell))
        });
        assert!(!xml.contains("Окончание табл."));
        // При этом таблица всё равно разбивается на части.
        assert!(xml.matches("<w:tbl>").count() >= 2);
    }

    #[test]
    fn covers_empty_table_zero_fr_sum_fixed_targets_and_nowrap_variants() {
        // 1. Empty body triggers `if !current.is_empty() || parts.is_empty()` with empty current.
        let empty = Table {
            number: "1.1".into(),
            columns: vec![ColSpec::Fixed(2000), ColSpec::Fixed(2000)],
            header: vec![row(&["A", "B"])],
            body: Vec::new(),
            borders: TableBorders::Hidden,
        };
        let parts = empty.split_into_parts(&[3000, 3000]);
        assert_eq!(parts.len(), 1);
        assert!(is_nowrap_cell(&Cell {
            runs: vec![Run::Code("12%".into()), Run::LineBreak, Run::text(" 34")],
            align: Align::Left,
        }));
        assert!(!is_nowrap_cell(&Cell {
            runs: vec![Run::Ref {
                target: "x".into()
            }],
            align: Align::Left,
        }));
        assert!(!is_nowrap_cell(&cell("123 abc")));

        // 2. fr_sum == 0.0 (Fraction(0.0)) and Fixed-only underflow (flexible.is_empty()).
        let cols_zero_fr = vec![ColSpec::Fixed(2000), ColSpec::Fraction(0.0)];
        let w1 = resolve_widths(&cols_zero_fr, PORTRAIT_USABLE, &[], &[]);
        assert_eq!(w1.iter().sum::<u32>(), PORTRAIT_USABLE);

        let cols_fixed_underflow = vec![ColSpec::Fixed(1000), ColSpec::Fixed(1000)];
        let w2 = resolve_widths(&cols_fixed_underflow, PORTRAIT_USABLE, &[], &[]);
        assert_eq!(w2.iter().sum::<u32>(), PORTRAIT_USABLE);

        // 3. Auto column width uses Code and non-text runs cleanly.
        let auto_header = vec![Row {
            cells: vec![Cell {
                runs: vec![Run::Code("fn_name".into()), Run::LineBreak],
                align: Align::Left,
            }],
            kind: TableRowKind::Header,
        }];
        let w3 = resolve_widths(&[ColSpec::Auto], PORTRAIT_USABLE, &auto_header, &[]);
        assert_eq!(w3[0], (7 * CHAR_TWIPS).clamp(MIN_COL, AUTO_CAP));

        // 4. Remainder distribution (`extra % targets.len() > 0`): 3 * 1000 = 3000; 9638 - 3000 = 6638; 6638 % 3 = 2.
        let w_rem = resolve_widths(
            &[
                ColSpec::Fixed(1000),
                ColSpec::Fixed(1000),
                ColSpec::Fixed(1000),
            ],
            PORTRAIT_USABLE,
            &[],
            &[],
        );
        assert_eq!(w_rem.iter().sum::<u32>(), PORTRAIT_USABLE);
    }
}
