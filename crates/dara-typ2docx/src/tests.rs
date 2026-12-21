use std::path::Path;
use std::str::FromStr;

use super::{
    CompileOptions, DocMetadata, DocxEngine, compile, extract_set_document, inject_bibitems,
    literal_string, resolve_metadata, resolve_reference_docx, sanitize_bibitem_body,
    split_bibitem_runs,
};
use crate::ir::{Block, Document, Run};
use crate::world::ProjectWorld;

#[test]
fn sanitize_bibitem_body_preserves_https_urls() {
    let body = "Источник. – URL: https://example.com/path (дата обращения: 17.04.2026).";

    assert_eq!(
        sanitize_bibitem_body(body),
        "Источник. – URL: https://example.com/path (дата обращения: 17.04.2026)."
    );
}

#[test]
fn sanitize_bibitem_body_removes_typst_line_comments() {
    let body = "Источник. // служебный комментарий\nПродолжение.";

    assert_eq!(sanitize_bibitem_body(body), "Источник. Продолжение.");
}

#[test]
fn sanitize_bibitem_body_keeps_escaped_underscore_in_url() {
    // `\_` is an escaped Typst underscore: must remain a literal `_` rather than being
    // stripped as italic markup (keeping `services_news`, not `servicesnews`).
    let body = "Режим доступа: https://example.com/docs/services\\_news/2015/0302.";

    assert_eq!(
        sanitize_bibitem_body(body),
        "Режим доступа: https://example.com/docs/services_news/2015/0302."
    );
}

#[test]
fn sanitize_bibitem_body_preserves_journal_separator() {
    let body = "Статья [Текст] / А. А. Автор // Журнал. – 2024. – № 1. – С. 1–5.";

    assert_eq!(
        sanitize_bibitem_body(body),
        "Статья [Текст] / А. А. Автор // Журнал. – 2024. – № 1. – С. 1–5."
    );
}

#[test]
fn sanitize_bibitem_body_handles_comment_eof_and_escapes() {
    assert_eq!(
        sanitize_bibitem_body("Текст *жирный*\\ и \\#хеш \\z // tail"),
        "Текст жирный и #хеш \\z"
    );
}

#[test]
fn split_bibitem_runs_extracts_urls_and_handles_empty() {
    let runs = split_bibitem_runs(
        "https://example.com/root и См. https://example.com/a?x=1. и http://example.org/b).",
    );
    assert_eq!(runs.len(), 6);
    assert!(matches!(&runs[2], Run::Hyperlink { url, .. } if url == "https://example.com/a?x=1"));
    assert!(matches!(&runs[4], Run::Hyperlink { url, .. } if url == "http://example.org/b"));

    let empty = split_bibitem_runs("");
    assert!(matches!(empty.as_slice(), [Run::Text { text, .. }] if text.is_empty()));
}

#[test]
fn docx_engine_from_str_parses_aliases_and_rejects_unknown() {
    assert_eq!(DocxEngine::from_str("manual").unwrap(), DocxEngine::Manual);
    assert_eq!(DocxEngine::from_str("v1").unwrap(), DocxEngine::Manual);
    assert_eq!(
        DocxEngine::from_str("docx-rust").unwrap(),
        DocxEngine::DocxRust
    );
    assert_eq!(DocxEngine::from_str("v2").unwrap(), DocxEngine::DocxRust);
    assert!(DocxEngine::from_str("latex").is_err());
}

#[test]
fn resolve_reference_docx_handles_absolute_and_relative_paths() {
    let root = Path::new("/tmp/acme-project");
    assert_eq!(
        resolve_reference_docx(root, Path::new("/tmp/ref.docx")),
        Path::new("/tmp/ref.docx")
    );
    assert_eq!(
        resolve_reference_docx(root, Path::new("ref.docx")),
        Path::new("/tmp/acme-project/ref.docx")
    );
}

#[test]
fn compile_handles_reference_docx_and_errors() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let ref_path = tmp.path().join("ref.docx");
    std::fs::write(&ref_path, b"PK\x03\x04fake").expect("write ref");

    let art = compile(CompileOptions {
        project_root: tmp.path().to_path_buf(),
        entry: tmp.path().join("main.typ"),
        reference_docx: Some(Path::new("ref.docx").to_path_buf()),
        engine: DocxEngine::Manual,
        metadata: DocMetadata::default(),
    })
    .expect("reference docx returned");
    assert_eq!(art.docx, b"PK\x03\x04fake");

    let missing = compile(CompileOptions {
        project_root: tmp.path().to_path_buf(),
        entry: tmp.path().join("main.typ"),
        reference_docx: Some(Path::new("missing.docx").to_path_buf()),
        engine: DocxEngine::Manual,
        metadata: DocMetadata::default(),
    });
    assert!(missing.is_err());

    std::fs::write(tmp.path().join("ok.typ"), "= Раздел\n\nТекст.").expect("write ok");
    for eng in [DocxEngine::Manual, DocxEngine::DocxRust] {
        let ok = compile(CompileOptions {
            project_root: tmp.path().to_path_buf(),
            entry: tmp.path().join("ok.typ"),
            reference_docx: None,
            engine: eng,
            metadata: DocMetadata::default(),
        })
        .expect("compile ok");
        assert!(!ok.docx.is_empty());
    }

    std::fs::write(tmp.path().join("bad.typ"), "#invalid_fn(").expect("write bad");
    let bad = compile(CompileOptions {
        project_root: tmp.path().to_path_buf(),
        entry: tmp.path().join("bad.typ"),
        reference_docx: None,
        engine: DocxEngine::Manual,
        metadata: DocMetadata::default(),
    });
    assert!(bad.is_err());
}

#[test]
fn inject_bibitems_inserts_after_sources_heading_or_appends() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let entry = tmp.path().join("main.typ");
    std::fs::write(
        &entry,
        "= Тест\n\n#bibitem(\"k1\", [Acme Guide https://example.com])\n",
    )
    .expect("write typ");
    let world = ProjectWorld::new_with_options(
        tmp.path(),
        &entry,
        crate::world::WorldOptions {
            load_system_fonts: false,
        },
    )
    .expect("world");
    let _ = crate::converter::compile_project(&world).expect("compile");

    let mut doc_with_heading = Document {
        blocks: vec![
            Block::Paragraph {
                runs: vec![Run::text("intro")],
                align: crate::ir::Align::Left,
            },
            Block::Heading {
                level: 1,
                runs: vec![
                    Run::text("Список"),
                    Run::LineBreak,
                    Run::Code("используемых".into()),
                    Run::Hyperlink {
                        url: "https://example.com".into(),
                        body: vec![Run::text(" источников")],
                    },
                    Run::Ref {
                        target: "lbl".into(),
                    },
                ],
                label: None,
                numbered: false,
            },
            Block::Paragraph {
                runs: vec![Run::text("tail")],
                align: crate::ir::Align::Left,
            },
        ],
    };
    inject_bibitems(&mut doc_with_heading, &world);
    assert!(matches!(doc_with_heading.blocks[2], Block::BibItem(_)));

    let mut doc_without_heading = Document {
        blocks: vec![Block::PageBreak],
    };
    inject_bibitems(&mut doc_without_heading, &world);
    assert!(matches!(doc_without_heading.blocks[1], Block::BibItem(_)));

    // Also verify empty bibitems early return.
    let empty_entry = tmp.path().join("empty.typ");
    std::fs::write(&empty_entry, "= Empty").expect("write empty");
    let empty_world = ProjectWorld::new_with_options(
        tmp.path(),
        &empty_entry,
        crate::world::WorldOptions {
            load_system_fonts: false,
        },
    )
    .expect("empty world");
    let mut untouched = Document::default();
    inject_bibitems(&mut untouched, &empty_world);
    assert!(untouched.blocks.is_empty());
}

#[test]
fn resolve_metadata_and_set_document_parsing() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let entry = tmp.path().join("doc.typ");
    std::fs::write(
        &entry,
        "#set document(title: \"Report\", author: [Alice], keywords: (\"a\", [b], {c}), badpart)",
    )
    .expect("write doc");

    let already = resolve_metadata(
        DocMetadata {
            title: Some("Preset".into()),
            author: Some("Bob".into()),
            ..Default::default()
        },
        &tmp.path().join("nonexistent.typ"),
    );
    assert_eq!(already.title.as_deref(), Some("Preset"));

    let missing_file = resolve_metadata(DocMetadata::default(), &tmp.path().join("missing.typ"));
    assert!(missing_file.title.is_none());

    let parsed = resolve_metadata(DocMetadata::default(), &entry);
    assert_eq!(parsed.title.as_deref(), Some("Report"));
    assert_eq!(parsed.author.as_deref(), Some("Alice"));

    let only_title = resolve_metadata(
        DocMetadata {
            title: Some("FixedTitle".into()),
            ..Default::default()
        },
        &entry,
    );
    assert_eq!(only_title.title.as_deref(), Some("FixedTitle"));
    assert_eq!(only_title.author.as_deref(), Some("Alice"));

    let only_author = resolve_metadata(
        DocMetadata {
            author: Some("FixedAuthor".into()),
            ..Default::default()
        },
        &entry,
    );
    assert_eq!(only_author.title.as_deref(), Some("Report"));
    assert_eq!(only_author.author.as_deref(), Some("FixedAuthor"));

    assert!(extract_set_document("#set document(unclosed").is_none());
    let expr = "thesis.title";
    assert!(literal_string(Some(&expr)).is_none());
    assert!(literal_string(None).is_none());
}
