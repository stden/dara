//! Compile synthetic Typst projects and inspect the resulting Word packages.

#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::io::Read;
use std::path::{Path, PathBuf};

use typ2docx::{CompileOptions, compile};

struct Fixture {
    dir: tempfile::TempDir,
}

impl Fixture {
    fn new(source: &str) -> Self {
        let dir = tempfile::tempdir().expect("create temporary Typst project");
        std::fs::write(dir.path().join("main.typ"), source).expect("write Typst entry point");
        Self { dir }
    }

    fn root(&self) -> &Path {
        self.dir.path()
    }

    fn entry(&self) -> PathBuf {
        self.root().join("main.typ")
    }

    fn compile(&self) -> Vec<u8> {
        compile(CompileOptions {
            project_root: self.root().to_path_buf(),
            entry: self.entry(),
            reference_docx: None,
            engine: Default::default(),
            metadata: Default::default(),
        })
        .expect("compile Typst fixture")
        .docx
    }
}

fn compile_src(source: &str) -> Vec<u8> {
    Fixture::new(source).compile()
}

fn read_document_xml(docx: &[u8]) -> String {
    read_part(docx, "word/document.xml")
}

fn read_part(docx: &[u8], name: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(docx)).expect("open Word package");
    let mut part = zip.by_name(name).expect("open Word package part");
    let mut xml = String::new();
    part.read_to_string(&mut xml).expect("read XML part");
    xml
}

fn paragraph_xml_containing<'a>(xml: &'a str, needle: &str) -> &'a str {
    let needle_pos = xml.find(needle).expect("find paragraph text");
    let start = xml[..needle_pos]
        .rfind("<w:p>")
        .expect("find paragraph start");
    let end = xml[needle_pos..]
        .find("</w:p>")
        .map(|offset| needle_pos + offset + "</w:p>".len())
        .expect("find paragraph end");
    &xml[start..end]
}

fn style_xml<'a>(xml: &'a str, style_id: &str) -> &'a str {
    let needle = format!(r#"<w:style w:type="paragraph" w:styleId="{style_id}">"#);
    let start = xml.find(&needle).expect("find paragraph style");
    let end = xml[start..]
        .find("</w:style>")
        .map(|offset| start + offset + "</w:style>".len())
        .expect("find style end");
    &xml[start..end]
}

#[test]
fn local_figure_with_fig_arch_label_embeds_its_image() {
    let fixture =
        Fixture::new(r#"#figure(image("sample.svg"), caption: [Sample graphic]) <fig_arch>"#);
    std::fs::write(
        fixture.root().join("sample.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="8"><rect width="12" height="8" fill="blue"/></svg>"#,
    )
    .expect("write local SVG");

    let docx = fixture.compile();
    let document_xml = read_document_xml(&docx);
    assert!(document_xml.contains("Sample graphic"), "{document_xml}");
    assert!(document_xml.contains("<w:drawing>"), "{document_xml}");

    let relationships = read_part(&docx, "word/_rels/document.xml.rels");
    assert!(
        relationships.contains("media/image1.png"),
        "{relationships}"
    );

    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(docx)).expect("open Word package");
    let mut image = archive
        .by_name("word/media/image1.png")
        .expect("find embedded image");
    let mut signature = [0; 8];
    image
        .read_exact(&mut signature)
        .expect("read PNG signature");
    assert_eq!(&signature, b"\x89PNG\r\n\x1a\n");
}

#[test]
fn caption_text_and_title_fields_load_from_project_yaml() {
    let fixture = Fixture::new(
        r#"#let fields = yaml("fields.yml")
#align(center)[#text(weight: "bold")[#fields.organization]]

#line(length: 100%)

#grid(columns: (1fr, 2fr), [Author], [#underline[#fields.author]])

#text(size: 24pt)[#fields.title]
"#,
    );
    std::fs::write(
        fixture.root().join("fields.yml"),
        "organization: Acme Learning Center\nauthor: Alice Example\ntitle: Introduction to Geometry\n",
    )
    .expect("write synthetic YAML fields");

    let xml = read_document_xml(&fixture.compile());
    assert!(xml.contains("Acme Learning Center"), "{xml}");
    assert!(xml.contains("<w:pBdr><w:bottom"), "{xml}");
    assert!(xml.contains("<w:tbl>"), "{xml}");
    let author = paragraph_xml_containing(&xml, "Alice Example");
    assert!(author.contains(r#"<w:u w:val="single"/>"#), "{author}");
    let title = paragraph_xml_containing(&xml, "Introduction to Geometry");
    assert!(title.contains(r#"<w:sz w:val="48"/>"#), "{title}");
}

include!("integration/captions_appendix.rs");
include!("integration/flowchart.rs");
include!("integration/font_size.rs");
include!("integration/formulas.rs");
include!("integration/headings_math.rs");
include!("integration/lists_compile.rs");
include!("integration/package_styles.rs");
include!("integration/reference_docx.rs");
