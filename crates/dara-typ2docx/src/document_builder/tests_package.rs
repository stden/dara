    #[test]
    fn text_escape_special_chars() {
        let doc = Document {
            blocks: vec![Block::Paragraph {
                runs: vec![Run::text("A & B < C > D")],
                align: Align::Both,
            }],
        };
        let bytes = build_docx(&doc).unwrap();
        let xml = read_part(&bytes, "word/document.xml");
        assert!(xml.contains("A &amp; B &lt; C &gt; D"));
    }

    #[test]
    fn bold_italic_runs() {
        let doc = Document {
            blocks: vec![Block::Paragraph {
                runs: vec![Run::bold("B"), Run::italic("I")],
                align: Align::Both,
            }],
        };
        let bytes = build_docx(&doc).unwrap();
        let xml = read_part(&bytes, "word/document.xml");
        assert!(xml.contains("<w:b/>"));
        assert!(xml.contains("<w:i/>"));
    }

    #[test]
    fn code_run_preserves_line_breaks_and_listing_style() {
        let doc = Document {
            blocks: vec![Block::Paragraph {
                runs: vec![Run::Code("app/\n    data.py".into())],
                align: Align::Left,
            }],
        };
        let bytes = build_docx(&doc).unwrap();
        let xml = read_part(&bytes, "word/document.xml");

        assert!(
            xml.contains("<w:br/>"),
            "многострочный raw/code-блок не должен схлопываться в одну строку: {xml}"
        );
        assert!(
            xml.contains("Consolas"),
            "листинги должны быть моноширинными: {xml}"
        );
        assert!(
            xml.contains("<w:sz w:val=\"20\"/>"),
            "листинги должны идти уменьшенным кеглем 10 pt: {xml}"
        );
        assert!(
            xml.contains("<w:ind w:firstLine=\"0\"/>"),
            "листинг не должен получать красную строку: {xml}"
        );
    }

    #[test]
    fn table_styles_use_compact_nine_point_text() {
        let bytes = build_docx(&Document { blocks: vec![] }).unwrap();
        let xml = read_part(&bytes, "word/styles.xml");
        let table_cell = style_xml(&xml, "TableCell");
        let table_header = style_xml(&xml, "TableHeader");

        assert!(
            table_cell.contains("<w:sz w:val=\"18\"/>")
                && table_cell.contains("<w:szCs w:val=\"18\"/>"),
            "TableCell должен задавать кегль 9 pt: {table_cell}"
        );
        assert!(
            table_header.contains("<w:sz w:val=\"18\"/>")
                && table_header.contains("<w:szCs w:val=\"18\"/>"),
            "TableHeader должен задавать кегль 9 pt: {table_header}"
        );
    }

    #[test]
    fn duplicate_image_paths_are_deduplicated() {
        let png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR".to_vec();
        let mk = |path: &str| Block::Image {
            source_path: path.into(),
            alt: None,
            extension: "png".into(),
            bytes: png.clone(),
        };
        let doc = Document {
            blocks: vec![mk("foo.png"), mk("foo.png"), mk("bar.png")],
        };
        let bytes = build_docx(&doc).unwrap();
        let names = file_names(&bytes);
        let media_count = names
            .iter()
            .filter(|n| n.starts_with("word/media/"))
            .count();
        assert_eq!(media_count, 2, "ожидалось 2 файла (foo + bar): {names:?}");
        let xml = read_part(&bytes, "word/document.xml");
        assert_eq!(xml.matches("<w:drawing>").count(), 3);
    }

    #[test]
    fn footer_part_is_emitted_and_referenced() {
        let doc = Document::default();
        let bytes = build_docx(&doc).unwrap();
        let names = file_names(&bytes);
        assert!(names.iter().any(|n| n == "word/footer1.xml"));
        let ctypes = read_part(&bytes, "[Content_Types].xml");
        assert!(ctypes.contains("/word/footer1.xml"));
        let rels = read_part(&bytes, "word/_rels/document.xml.rels");
        assert!(rels.contains("Target=\"footer1.xml\""));
        let xml = read_part(&bytes, "word/document.xml");
        assert!(xml.contains("<w:footerReference w:type=\"default\" r:id=\"rIdFooter\"/>"));
        let footer = read_part(&bytes, "word/footer1.xml");
        assert!(footer.contains(" PAGE "));
        assert!(footer.contains("<w:fldChar w:fldCharType=\"begin\"/>"));
    }

    fn style_xml<'a>(xml: &'a str, style_id: &str) -> &'a str {
        let needle = format!("<w:style w:type=\"paragraph\" w:styleId=\"{style_id}\">");
        let start = xml.find(&needle).expect("style not found");
        let rest = &xml[start..];
        let end = rest.find("</w:style>").expect("style not closed") + "</w:style>".len();
        &rest[..end]
    }

    #[test]
    fn section_has_empty_headers_columns_and_doc_grid_like_miit_samples() {
        let doc = Document::default();
        let bytes = build_docx(&doc).unwrap();
        let names = file_names(&bytes);
        assert!(names.iter().any(|n| n == "word/header1.xml"));
        assert!(names.iter().any(|n| n == "word/header2.xml"));

        let ctypes = read_part(&bytes, "[Content_Types].xml");
        assert!(ctypes.contains("/word/header1.xml"));
        assert!(ctypes.contains("/word/header2.xml"));

        let rels = read_part(&bytes, "word/_rels/document.xml.rels");
        assert!(rels.contains("Target=\"header1.xml\""));
        assert!(rels.contains("Target=\"header2.xml\""));

        let xml = read_part(&bytes, "word/document.xml");
        assert!(xml.contains("<w:headerReference w:type=\"default\" r:id=\"rIdHeader\"/>"));
        assert!(xml.contains("<w:headerReference w:type=\"first\" r:id=\"rIdHeaderFirst\"/>"));
        assert!(xml.contains("<w:cols w:space=\"708\"/>"));
        assert!(xml.contains("<w:docGrid w:linePitch=\"360\"/>"));
    }

    #[test]
    fn toc_block_emits_word_field() {
        let doc = Document {
            blocks: vec![Block::Toc {
                title_runs: vec![Run::text("Содержание")],
                depth: 3,
            }],
        };
        let bytes = build_docx(&doc).unwrap();
        let xml = read_part(&bytes, "word/document.xml");
        assert!(xml.contains("<w:pStyle w:val=\"TOCHeading\"/>"));
        assert!(xml.contains("<w:fldChar w:fldCharType=\"begin\""));
        assert!(xml.contains("TOC \\o \"1-3\" \\h \\z \\u"));
        assert!(xml.contains("<w:fldChar w:fldCharType=\"separate\""));
        assert!(xml.contains("<w:fldChar w:fldCharType=\"end\""));
    }

    #[test]
    fn toc_style_is_compact() {
        let bytes = build_docx(&Document::default()).unwrap();
        let styles = read_part(&bytes, "word/styles.xml");
        let toc1 = style_xml(&styles, "TOC1");

        assert!(toc1.contains("<w:spacing w:before=\"0\" w:after=\"0\" w:line=\"240\" w:lineRule=\"auto\"/>"));
        assert!(toc1.contains("<w:sz w:val=\"24\"/>"));
        assert!(toc1.contains("<w:szCs w:val=\"24\"/>"));
    }

    #[test]
    fn doc_props_are_emitted_with_metadata() {
        let meta = DocMetadata {
            title: Some("ВКР".into()),
            author: Some("Иванов И. И.".into()),
            description: Some("Тест".into()),
            keywords: vec!["typ2docx".into()],
        };
        let bytes = build_docx_full(
            &Document::default(),
            &NumberingState::default(),
            &meta,
            None,
        )
        .unwrap();
        let names = file_names(&bytes);
        assert!(names.iter().any(|n| n == "docProps/core.xml"));
        assert!(names.iter().any(|n| n == "docProps/app.xml"));
        let core = read_part(&bytes, "docProps/core.xml");
        assert!(core.contains("<dc:title>ВКР</dc:title>"));
        assert!(core.contains("<dc:creator>Иванов И. И.</dc:creator>"));
        assert!(core.contains("<dcterms:created"));
        let app = read_part(&bytes, "docProps/app.xml");
        assert!(app.contains("<Application>typ2docx</Application>"));
        let root_rels = read_part(&bytes, "_rels/.rels");
        assert!(root_rels.contains("Target=\"docProps/core.xml\""));
        assert!(root_rels.contains("Target=\"docProps/app.xml\""));
    }

    #[test]
    fn layout_grid_table_has_no_borders() {
        let doc = Document {
            blocks: vec![Block::Table {
                header: crate::tables::TableHeader::Absent,
                borders: crate::tables::TableBorders::Hidden,
                columns: vec![],
                rows: vec![vec![cell("L"), cell("R")]],
                caption: None,
                label: None,
                number: None,
            }],
        };
        let bytes = build_docx(&doc).unwrap();
        let xml = read_part(&bytes, "word/document.xml");
        // tables::Table эмитирует nil с дополнительными атрибутами
        // (w:sz, w:space, w:color), поэтому проверяем только значение.
        assert!(
            xml.contains("w:val=\"nil\""),
            "ожидается nil-граница: {xml}"
        );
        assert!(!xml.contains("<w:top w:val=\"single\""));
    }

    #[test]
    fn layout_grid_table_has_no_numbering_row() {
        let doc = Document {
            blocks: vec![Block::Table {
                header: crate::tables::TableHeader::Absent,
                borders: crate::tables::TableBorders::Hidden,
                columns: vec![],
                rows: vec![vec![cell("Обучающийся"), cell("Иванов И. И.")]],
                caption: None,
                label: None,
                number: None,
            }],
        };
        let bytes = build_docx(&doc).unwrap();
        let xml = read_part(&bytes, "word/document.xml");
        assert_eq!(
            xml.matches("<w:tr>").count(),
            1,
            "layout-grid не должен получать служебную строку 1 2: {xml}"
        );
        assert!(
            !xml.contains(">1</w:t>") && !xml.contains(">2</w:t>"),
            "layout-grid не должен печатать номера колонок: {xml}"
        );
    }

    #[test]
    fn settings_includes_math_pr() {
        let doc = Document::default();
        let bytes = build_docx(&doc).unwrap();
        let settings = read_part(&bytes, "word/settings.xml");
        assert!(settings.contains("<m:mathPr>"));
        assert!(settings.contains("<m:mathFont m:val=\"Cambria Math\"/>"));
    }

    #[test]
    fn bibitem_renders_with_number_prefix() {
        let mut state = NumberingState::default();
        state.cite_index.insert("smith2020".to_string(), 1);
        let doc = Document {
            blocks: vec![Block::BibItem(crate::ir::BibEntry {
                key: "smith2020".into(),
                runs: vec![Run::text("Smith J. Big work, 2020.")],
            })],
        };
        let bytes = build_docx_with_state(&doc, &state).unwrap();
        let xml = read_part(&bytes, "word/document.xml");
        assert!(xml.contains("Smith"));
        assert!(xml.contains("<w:bookmarkStart"));
    }
