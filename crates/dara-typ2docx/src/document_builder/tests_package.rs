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

    #[test]
    fn covers_v1_builder_edge_cases_toc_runs_bookmarks_images_and_package() {
        use crate::converter::LayoutInfo;
        use std::collections::HashMap;

        assert_eq!(format_utc_iso8601(None), "1970-01-01T00:00:00Z");

        // Prepare state with missing and present labels/cites to test resolved + unresolved paths.
        let mut state = NumberingState::default();
        state.cite_index.insert("src-1".into(), 1);
        state.labels.insert(
            "sec1".into(),
            ResolvedLabel {
                label: "1".into(),
                full_text: "глава 1".into(),
                ref_text: "1".into(),
                prefix: "1".into(),
            },
        );
        state.labels.insert(
            "sub_no_page".into(),
            ResolvedLabel {
                label: "1.1".into(),
                full_text: "§ 1.1".into(),
                ref_text: "1.1".into(),
                prefix: "1.1 ".into(),
            },
        );
        state.labels.insert(
            "src-1".into(),
            ResolvedLabel {
                label: "1".into(),
                full_text: "[1]".into(),
                ref_text: "[1]".into(),
                prefix: String::new(),
            },
        );

        let mut page_map = HashMap::new();
        page_map.insert("sec1".into(), 3);
        let layout = LayoutInfo {
            label_to_page: page_map,
            total_pages: 5,
        };

        // Cover every Cyrillic transliteration letter + collisions + digit-leading + empty bookmark
        let cyr_label = "абвгдеёжзийклмнопрстуфхцчшщъыьэюя";
        let coll_a = "duplicate_long_bookmark_name_prefix_alpha_01";
        let coll_b = "duplicate_long_bookmark_name_prefix_alpha_02";

        let doc = Document {
            blocks: vec![
                // Title page runs: normal paragraph + HorizontalRule before PageBreak clears on_title_page
                Block::Paragraph {
                    runs: vec![
                        Run::Text {
                            text: "Underlined sized".into(),
                            style: crate::ir::TextStyle::Underline,
                            size: Some(24),
                        },
                        Run::Code("fn_title".into()),
                        Run::LineBreak,
                        Run::InlineMath(crate::math_handler::MathNode::Ident("m".into())),
                        Run::text("Title"),
                        Run::Hyperlink {
                            url: "https://example.com".into(),
                            body: vec![
                                Run::LineBreak,
                                Run::Ref { target: "sec1".into() },
                                Run::Ref { target: "missing_ref".into() },
                                Run::Cite { key: "src-1".into() },
                                Run::Cite { key: "missing_cite".into() },
                                Run::CiteGroup {
                                    keys: vec!["src-1".into(), "missing_cite".into()],
                                },
                                Run::Hyperlink {
                                    url: "https://example.org".into(),
                                    body: vec![Run::text("nested")],
                                },
                            ],
                        },
                        Run::Hyperlink {
                            url: "https://example.net".into(),
                            body: Vec::new(),
                        },
                        Run::Ref { target: "src-1".into() },
                        Run::Ref { target: "unknown_ref".into() },
                        Run::Cite { key: "missing_cite".into() },
                        Run::CiteGroup {
                            keys: vec!["src-1".into(), "missing_cite".into()],
                        },
                    ],
                    align: Align::Right,
                },
                Block::HorizontalRule,
                Block::PageBreak,
                Block::HorizontalRule,
                Block::PageBreak,
                // TOC with title runs and depth filtering (levels 1, 2, 3, 4)
                Block::Toc {
                    title_runs: vec![Run::text("СОДЕРЖАНИЕ")],
                    depth: 3,
                },
                Block::Toc {
                    title_runs: Vec::new(),
                    depth: 2,
                },
                // Both-aligned normal paragraph after title page clears on_title_page (headings.rs:149)
                Block::Paragraph {
                    runs: vec![Run::text("Обычный абзац с красной строкой.")],
                    align: Align::Both,
                },
                // Headings H1..H3, unnumbered H1, appendix marker, heading runs variants
                Block::Heading {
                    level: 1,
                    runs: vec![
                        Run::text("Введение "),
                        Run::Code("code".into()),
                        Run::LineBreak,
                        Run::InlineMath(crate::math_handler::MathNode::Ident("x".into())),
                        Run::Hyperlink {
                            url: "https://example.com".into(),
                            body: vec![Run::text("link")],
                        },
                        Run::Ref { target: "sec1".into() },
                        Run::Ref { target: "missing".into() },
                        Run::Cite { key: "src-1".into() },
                        Run::CiteGroup {
                            keys: vec!["src-1".into()],
                        },
                    ],
                    label: None,
                    numbered: false,
                },
                Block::Heading {
                    level: 1,
                    runs: vec![Run::text("Основы")],
                    label: Some("sec1".into()),
                    numbered: true,
                },
                Block::Heading {
                    level: 1,
                    runs: vec![Run::text("Приложение А")],
                    label: Some("app_a".into()),
                    numbered: false,
                },
                Block::Heading {
                    level: 2,
                    runs: vec![Run::text("Подраздел")],
                    label: Some("sub_no_page".into()),
                    numbered: true,
                },
                Block::Heading {
                    level: 2,
                    runs: vec![Run::text("Без номера H2")],
                    label: Some("a-!".into()),
                    numbered: false,
                },
                Block::Heading {
                    level: 3,
                    runs: vec![Run::text("Пункт 3")],
                    label: Some(cyr_label.into()),
                    numbered: true,
                },
                Block::Heading {
                    level: 4,
                    runs: vec![Run::text("Глубокий H4")],
                    label: Some(coll_a.into()),
                    numbered: true,
                },
                Block::Heading {
                    level: 4,
                    runs: vec![Run::text("Глубокий H4b")],
                    label: Some("---".into()),
                    numbered: true,
                },
                Block::Heading {
                    level: 5,
                    runs: vec![Run::text("Цифровой H5")],
                    label: Some("999digits".into()),
                    numbered: true,
                },
                // Equations: with number, without number+with label, and without number+without label
                Block::Equation {
                    math: crate::math_handler::MathNode::Ident("n".into()),
                    label: Some("eq_num".into()),
                    number: Some("1.1".into()),
                },
                Block::Equation {
                    math: crate::math_handler::MathNode::Ident("a".into()),
                    label: Some("eq_lbl".into()),
                    number: None,
                },
                Block::Equation {
                    math: crate::math_handler::MathNode::Ident("b".into()),
                    label: None,
                    number: None,
                },
                // Figure without caption AND figure with caption+number (blocks.rs:73)
                Block::Figure {
                    caption: Some(vec![Run::text("Подпись с номером")]),
                    body: Vec::new(),
                    label: None,
                    number: Some("1.1".into()),
                },
                Block::Figure {
                    caption: None,
                    body: vec![
                        Block::Paragraph {
                            runs: vec![Run::text("Nested paragraph")],
                            align: Align::Left,
                        },
                        Block::Image {
                            source_path: "embedded-image".into(),
                            alt: Some("inline empty".into()),
                            extension: "svg".into(),
                            bytes: Vec::new(),
                        },
                        Block::Image {
                            source_path: "".into(),
                            alt: None,
                            extension: "svg".into(),
                            bytes: b"<svg/>".to_vec(),
                        },
                        Block::Image {
                            source_path: "bad.png".into(),
                            alt: None,
                            extension: "png".into(),
                            bytes: png_with_size(0, 0),
                        },
                    ],
                    label: Some("999digits".into()),
                    number: None,
                },
                // Table with caption+number (blocks.rs:43) and numeric cell containing Code, LineBreak, Hyperlink, Ref
                Block::Table {
                    header: crate::tables::TableHeader::Absent,
                    borders: crate::tables::TableBorders::Visible,
                    columns: vec![crate::tables::ColSpec::Fixed(2000)],
                    rows: vec![vec![TableCell {
                        runs: vec![
                            Run::Code("12,3%".into()),
                            Run::LineBreak,
                            Run::Hyperlink {
                                url: "https://example.com".into(),
                                body: vec![Run::text(" 34")],
                            },
                            Run::Ref { target: "sec1".into() },
                        ],
                        align: Align::Left,
                    }]],
                    caption: Some(vec![Run::text("Таблица")]),
                    label: Some(coll_a.into()),
                    number: Some("1.1".into()),
                },
                // Second bookmark colliding on 40-char truncated prefix + unindexed BibItem
                Block::BibItem(crate::ir::BibEntry {
                    key: coll_b.into(),
                    runs: vec![Run::text("Unindexed source.")],
                }),
                // Hidden layout grid table AFTER title page (hits tables_media.rs line="360")
                Block::Table {
                    header: crate::tables::TableHeader::Absent,
                    borders: crate::tables::TableBorders::Hidden,
                    columns: vec![crate::tables::ColSpec::Fixed(2000)],
                    rows: vec![vec![TableCell {
                        runs: vec![Run::text("Body grid cell")],
                        align: Align::Left,
                    }]],
                    caption: None,
                    label: None,
                    number: None,
                },
                Block::Flowchart(crate::ir::FlowchartSpec {
                    nodes: vec![
                        crate::ir::FlowchartNode {
                            id: "a".into(),
                            label: "Start".into(),
                            shape: crate::ir::FlowchartShape::Rect,
                            col: 0.0,
                            row: 0.0,
                            w: 1.0,
                            h: 1.0,
                        },
                        crate::ir::FlowchartNode {
                            id: "b".into(),
                            label: "End".into(),
                            shape: crate::ir::FlowchartShape::Ellipse,
                            col: 0.0,
                            row: 1.0,
                            w: 1.0,
                            h: 1.0,
                        },
                    ],
                    edges: vec![crate::ir::FlowchartEdge {
                        from: "a".into(),
                        to: "b".into(),
                        label: None,
                    }],
                    cell_w_cm: 4.0,
                    cell_h_cm: 1.6,
                }),
            ],
        };

        let bytes = build_docx_full(&doc, &state, &DocMetadata::default(), Some(&layout))
            .expect("build_docx_full succeeds");
        let xml = read_part(&bytes, "word/document.xml");
        assert!(xml.contains("СОДЕРЖАНИЕ"));
        assert!(xml.contains("PAGEREF"));
        assert!(xml.contains("ГЛАВА 1. ОСНОВЫ"));
        assert!(xml.contains("w:jc w:val=\"right\""));
        assert!(xml.contains("w:name=\"bm_999digits\""));
        assert!(xml.contains("w:name=\"bm\""));
        assert!(xml.contains("[?]"));
        assert!(xml.contains("Unindexed source."));
        assert!(xml.contains("w:line=\"360\""));

        // Exercise all ZIP writer I/O error branches in build_docx_to_writer
        struct FailingSeekWriter {
            inner: std::io::Cursor<Vec<u8>>,
            ops_left: usize,
            failed: bool,
        }
        impl std::io::Write for FailingSeekWriter {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                if self.failed || self.ops_left == 0 {
                    self.failed = true;
                    return Err(std::io::Error::other("simulated write failure"));
                }
                self.ops_left -= 1;
                self.inner.write(buf)
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        impl std::io::Seek for FailingSeekWriter {
            fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
                if self.failed {
                    return Err(std::io::Error::other("simulated seek failure"));
                }
                self.inner.seek(pos)
            }
        }

        let media_doc = Document {
            blocks: vec![Block::Image {
                source_path: "chart.png".into(),
                alt: Some("chart".into()),
                extension: "png".into(),
                bytes: png_with_size(16, 16),
            }],
        };
        let mut saw_ok = false;
        for step in 0..300 {
            let mut writer = FailingSeekWriter {
                inner: std::io::Cursor::new(Vec::new()),
                ops_left: step,
                failed: false,
            };
            let _ = std::io::Write::flush(&mut writer);
            if super::build_docx_to_writer(
                &media_doc,
                &NumberingState::default(),
                &DocMetadata::default(),
                None,
                writer,
            )
            .is_ok()
            {
                saw_ok = true;
                break;
            }
        }
        assert!(saw_ok);
    }
