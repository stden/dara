    #[test]
    fn empty_document_is_valid_zip() {
        let doc = Document::default();
        let bytes = build_docx(&doc).unwrap();
        let names = file_names(&bytes);
        for required in &[
            "[Content_Types].xml",
            "_rels/.rels",
            "word/document.xml",
            "word/styles.xml",
            "word/numbering.xml",
            "word/_rels/document.xml.rels",
        ] {
            assert!(names.iter().any(|n| n == *required), "нет {required}");
        }
    }

    #[test]
    fn document_xml_declares_math_namespace() {
        let doc = Document {
            blocks: vec![Block::Paragraph {
                runs: vec![Run::text("hi")],
                align: Align::Both,
            }],
        };
        let bytes = build_docx(&doc).unwrap();
        let xml = read_part(&bytes, "word/document.xml");
        assert!(
            xml.contains("xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\""),
            "в корне document.xml должен быть xmlns:m"
        );
    }

    #[test]
    fn page_break_emits_w_br_type_page() {
        let doc = Document {
            blocks: vec![Block::PageBreak],
        };
        let bytes = build_docx(&doc).unwrap();
        let xml = read_part(&bytes, "word/document.xml");
        assert!(xml.contains("<w:br w:type=\"page\"/>"));
    }

    #[test]
    fn hyperlink_creates_relationship_and_anchor() {
        let doc = Document {
            blocks: vec![Block::Paragraph {
                runs: vec![Run::Hyperlink {
                    url: "https://example.com".into(),
                    body: vec![Run::text("Ссылка")],
                }],
                align: Align::Both,
            }],
        };
        let bytes = build_docx(&doc).unwrap();
        let xml = read_part(&bytes, "word/document.xml");
        let rels = read_part(&bytes, "word/_rels/document.xml.rels");
        assert!(xml.contains("<w:hyperlink"));
        assert!(rels.contains("https://example.com"));
        assert!(rels.contains("hyperlink"));
    }

    // Регрессия C14: тело гиперссылки с Code/InlineMath не должно теряться —
    // раньше эти варианты роняли, оставляя пустой <w:hyperlink></w:hyperlink>.
    #[test]
    fn hyperlink_body_keeps_code_and_math_runs() {
        let doc = Document {
            blocks: vec![Block::Paragraph {
                runs: vec![Run::Hyperlink {
                    url: "https://example.com".into(),
                    body: vec![
                        Run::Code("pip install".into()),
                        Run::InlineMath(crate::math_handler::MathNode::Ident("x".into())),
                    ],
                }],
                align: Align::Both,
            }],
        };
        let bytes = build_docx(&doc).unwrap();
        let xml = read_part(&bytes, "word/document.xml");
        let start = xml.find("<w:hyperlink").unwrap();
        let end = xml[start..].find("</w:hyperlink>").unwrap() + start;
        let inner = &xml[start..end];
        assert!(inner.contains("pip install"), "код потерян: {inner}");
        assert!(inner.contains("<m:oMath"), "inline-формула потеряна: {inner}");
        assert!(inner.contains("<w:r>"), "пустая гиперссылка: {inner}");
    }

    #[test]
    fn image_block_creates_media_entry() {
        let png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR".to_vec();
        let doc = Document {
            blocks: vec![Block::Image {
                source_path: "test.png".into(),
                alt: Some("alt".into()),
                extension: "png".into(),
                bytes: png,
            }],
        };
        let bytes = build_docx(&doc).unwrap();
        let names = file_names(&bytes);
        assert!(
            names.iter().any(|n| n.starts_with("word/media/image1.")),
            "ожидалась запись word/media/image1.* в архиве: {names:?}"
        );
        let xml = read_part(&bytes, "word/document.xml");
        assert!(xml.contains("<w:drawing>"));
        assert!(xml.contains("<a:blip r:embed="));
        let rels = read_part(&bytes, "word/_rels/document.xml.rels");
        assert!(rels.contains("media/image1.png"));
    }

    #[test]
    fn image_block_preserves_png_aspect_ratio() {
        let doc = Document {
            blocks: vec![Block::Image {
                source_path: "wide.png".into(),
                alt: Some("wide".into()),
                extension: "png".into(),
                bytes: png_with_size(200, 100),
            }],
        };
        let bytes = build_docx(&doc).unwrap();
        let xml = read_part(&bytes, "word/document.xml");
        assert!(
            xml.contains("<wp:extent cx=\"6120130\" cy=\"3060065\"/>"),
            "PNG 2:1 должен сохранять пропорции в wp:extent: {xml}"
        );
        assert!(
            xml.contains("<a:ext cx=\"6120130\" cy=\"3060065\"/>"),
            "PNG 2:1 должен сохранять пропорции в a:ext: {xml}"
        );
    }

    #[test]
    fn portrait_png_fits_available_page_height() {
        let doc = Document {
            blocks: vec![Block::Image {
                source_path: "portrait.png".into(),
                alt: Some("portrait".into()),
                extension: "png".into(),
                bytes: png_with_size(100, 200),
            }],
        };
        let bytes = build_docx(&doc).unwrap();
        let xml = read_part(&bytes, "word/document.xml");
        assert!(
            xml.contains("<wp:extent cx=\"3600000\" cy=\"7200000\"/>"),
            "портретный PNG должен влезать по высоте страницы: {xml}"
        );
    }

    #[test]
    fn cite_run_emits_bracketed_number_with_state() {
        let mut state = NumberingState::default();
        state.cite_index.insert("k1".to_string(), 7);
        let doc = Document {
            blocks: vec![Block::Paragraph {
                runs: vec![Run::Cite { key: "k1".into() }],
                align: Align::Both,
            }],
        };
        let bytes = build_docx_with_state(&doc, &state).unwrap();
        let xml = read_part(&bytes, "word/document.xml");
        assert!(xml.contains("[7]"));
    }

    #[test]
    fn ref_run_resolves_via_labels() {
        let mut state = NumberingState::default();
        state.labels.insert(
            "fig-x".into(),
            ResolvedLabel {
                label: "1.2".into(),
                full_text: "рисунок 1.2".into(),
                ref_text: "1.2".into(),
                prefix: String::new(),
            },
        );
        let doc = Document {
            blocks: vec![Block::Paragraph {
                runs: vec![Run::Ref {
                    target: "fig-x".into(),
                }],
                align: Align::Both,
            }],
        };
        let bytes = build_docx_with_state(&doc, &state).unwrap();
        let xml = read_part(&bytes, "word/document.xml");
        assert!(xml.contains("1.2"));
        assert!(!xml.contains("рисунок 1.2"));
    }

    #[test]
    fn unresolved_ref_keeps_label_for_diagnostics() {
        let doc = Document {
            blocks: vec![Block::Paragraph {
                runs: vec![Run::Ref {
                    target: "missing_label".into(),
                }],
                align: Align::Both,
            }],
        };
        let bytes = build_docx(&doc).unwrap();
        let xml = read_part(&bytes, "word/document.xml");
        assert!(xml.contains("[missing_label?]"));
        assert!(!xml.contains("<w:t xml:space=\"preserve\">?</w:t>"));
    }

    #[test]
    fn bookmark_names_are_word_compatible() {
        let mut state = NumberingState::default();
        state.labels.insert(
            "fig-trend:2026".into(),
            ResolvedLabel {
                label: "1.2".into(),
                full_text: "рисунок 1.2".into(),
                ref_text: "1.2".into(),
                prefix: String::new(),
            },
        );
        let doc = Document {
            blocks: vec![
                Block::Paragraph {
                    runs: vec![Run::Ref {
                        target: "fig-trend:2026".into(),
                    }],
                    align: Align::Both,
                },
                Block::Figure {
                    caption: Some(vec![Run::text("Подпись")]),
                    body: vec![],
                    label: Some("fig-trend:2026".into()),number: None,
                },
            ],
        };
        let bytes = build_docx_with_state(&doc, &state).unwrap();
        let xml = read_part(&bytes, "word/document.xml");
        assert!(xml.contains("w:name=\"fig_trend_2026\""));
        assert!(xml.contains("w:anchor=\"fig_trend_2026\""));
        assert!(!xml.contains("fig-trend:2026"));
    }

    #[test]
    fn bookmark_names_transliterate_cyrillic_like_python_pipeline() {
        let mut state = NumberingState::default();
        state.labels.insert(
            "раздел:рисунок-2026".into(),
            ResolvedLabel {
                label: "1.2".into(),
                full_text: "рисунок 1.2".into(),
                ref_text: "1.2".into(),
                prefix: String::new(),
            },
        );
        let doc = Document {
            blocks: vec![
                Block::Paragraph {
                    runs: vec![Run::Ref {
                        target: "раздел:рисунок-2026".into(),
                    }],
                    align: Align::Both,
                },
                Block::Figure {
                    caption: Some(vec![Run::text("Подпись")]),
                    body: vec![],
                    label: Some("раздел:рисунок-2026".into()),number: None,
                },
            ],
        };
        let bytes = build_docx_with_state(&doc, &state).unwrap();
        let xml = read_part(&bytes, "word/document.xml");
        assert!(xml.contains("w:name=\"razdel_risunok_2026\""));
        assert!(xml.contains("w:anchor=\"razdel_risunok_2026\""));
        assert!(!xml.contains("w:name=\"bm_2026\""));
    }

    #[test]
    fn source_links_use_numeric_bookmarks() {
        let mut state = NumberingState::default();
        state.cite_index.insert("src-fz-196".to_string(), 7);
        let doc = Document {
            blocks: vec![
                Block::Paragraph {
                    runs: vec![Run::Cite {
                        key: "src-fz-196".into(),
                    }],
                    align: Align::Both,
                },
                Block::BibItem(crate::ir::BibEntry {
                    key: "src-fz-196".into(),
                    runs: vec![Run::text("Федеральный закон.")],
                }),
            ],
        };
        let bytes = build_docx_with_state(&doc, &state).unwrap();
        let xml = read_part(&bytes, "word/document.xml");
        assert!(xml.contains("w:name=\"src_7\""));
        assert!(xml.contains("w:anchor=\"src_7\""));
        assert!(!xml.contains("src-fz-196"));
    }

    #[test]
    fn heading_emits_correct_style() {
        let doc = Document {
            blocks: vec![Block::Heading {
                level: 1,
                runs: vec![Run::text("Глава 1")],
                label: None,
                numbered: true,
            }],
        };
        let bytes = build_docx(&doc).unwrap();
        let xml = read_part(&bytes, "word/document.xml");
        assert!(xml.contains("<w:pStyle w:val=\"Heading1\"/>"));
    }

    #[test]
    fn bullet_list_emits_num_pr_per_item() {
        let mk = |text: &str| ListItem {
            runs: vec![Run::text(text)],
            children: Vec::new(),
            child_list_kind: None,
        };
        let doc = Document {
            blocks: vec![Block::List {
                kind: ListKind::Unordered,
                items: vec![mk("один"), mk("два")],
            }],
        };
        let bytes = build_docx(&doc).unwrap();
        let xml = read_part(&bytes, "word/document.xml");
        assert_eq!(xml.matches("<w:numPr>").count(), 2);
        assert_eq!(xml.matches("<w:numId w:val=\"1\"/>").count(), 2);
    }

    #[test]
    fn nested_list_uses_ilvl_1() {
        let doc = Document {
            blocks: vec![Block::List {
                kind: ListKind::Unordered,
                items: vec![ListItem {
                    runs: vec![Run::text("верх")],
                    children: vec![ListItem {
                        runs: vec![Run::text("низ")],
                        children: vec![],
                        child_list_kind: None,
                    }],
                    child_list_kind: None,
                }],
            }],
        };
        let bytes = build_docx(&doc).unwrap();
        let xml = read_part(&bytes, "word/document.xml");
        assert!(xml.contains("<w:ilvl w:val=\"0\"/>"));
        assert!(xml.contains("<w:ilvl w:val=\"1\"/>"));
    }

