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

#[test]
fn converter_covers_tables_grids_figures_images_lists_outlines_and_appendices() {
    let fixture = Fixture::new(
        r##"#set page(paper: "a4")

#outline(title: [Моё содержание], depth: 2)
#outline(title: none)
#outline(title: auto)

= Содержание
= Определения, обозначения и сокращения

= Первый раздел <sec1>
#heading(level: 1, numbering: "1.1")[Явный #link("https://example.com")[линк] \ перенос]
#heading(level: 2, numbering: none)[Без номера]

Текст с #text(size: 1em)[em-размером], #text(style: "italic")[курсивом], 'одинарной', "двойной", `код` и #cite(<k1>).
См. @sec1 и #link("https://example.com")[сайт] и #box()[].
$ #text(fill: red)[m] $

#pad(2pt)[Внутри #box[бокса].]

#table(
  columns: (50%, 60pt, 1fr),
  align: (right, center, left),
  table.header([A], [B], table.hline()),
  table.footer(table.hline(), [F1], [F2]),
  table.hline(),
  [1], [2], [3],
  [4],
)

#table(
  columns: 2,
  align: (c, r) => center,
  [X], [Y], [Z],
)

#grid(
  columns: (1fr, 50pt),
  grid.header([GH1], [GH2], grid.hline()),
  grid.footer(grid.hline(), [GF1], [GF2]),
  grid.hline(),
  [G1], [G2], [G3],
)

#figure(
  grid(
    columns: 1,
    grid.header(image("ok.jpeg"), grid.hline()),
    grid.footer(grid.hline(), image("bad.svg")),
    block(image("good.svg", alt: "good")),
  ),
  caption: [Картинки внутри grid в figure],
) <fig_grid_imgs>

#figure(
  text(size: 8pt)[#align(center)[#box[#table(columns: 2, [T1], [T2], [T3], [T4])]]],
  caption: [Таблица в фигуре],
  kind: table,
) <fig_tbl>

#figure(
  align(center)[#pad(1pt)[#box[#stack(
    spacing: 2pt,
    link("https://example.com", image("bad.svg", alt: "bad svg")),
    grid(
      columns: 1,
      grid.header([H]),
      grid.footer([F]),
      grid.hline(),
      image("ok.jpeg"),
    ),
  )]]],
  caption: [Комбинированная фигура],
) <fig_combo>

#image("bad.svg", alt: "standalone bad svg")
#image.decode(bytes((0x47, 0x49, 0x46, 0x38, 0x39, 0x61)), format: "gif")
#image.decode(bytes((0xff, 0xd8, 0xff, 0xe0)), format: "jpg")

/ Термин 1: Описание 1
/ Термин 2: Описание 2

1. Нумерованный пункт один
2. Нумерованный пункт два

где: $a$ — параметр один;\
$b$ — параметр два.

#list(
  [Элемент списка без точки],
)

Продолжение открытого пункта списка.

#list([Второй список с точкой.])

#metadata((other: 42))

#pagebreak()

= Приложения
== Дополнение А
== Дополнение Б
== Дополнение В
== Дополнение Г
== Дополнение Д
== Дополнение Е
== Дополнение Ж
== Дополнение И
== Дополнение К
== Дополнение Л
== Дополнение М
== Дополнение сверх лимита

= Заключение

#bibitem("k1", [Acme Guide, 2026.])
"##,
    );

    std::fs::write(
        fixture.root().join("bad.svg"),
        b"<svg width=\"0\" height=\"0\"/>",
    )
    .expect("write bad svg");
    std::fs::write(
        fixture.root().join("good.svg"),
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12"><rect width="12" height="12" fill="red"/></svg>"#,
    )
    .expect("write good svg");
    let jpeg = b"\xff\xd8\xff\xe0\x00\x10JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00\xff\xd9";
    std::fs::write(fixture.root().join("ok.jpeg"), jpeg).expect("write jpeg");

    let xml = read_document_xml(&fixture.compile());
    assert!(xml.contains("Моё содержание"), "{xml}");
    assert!(xml.contains("Приложение М"), "{xml}");
    assert!(xml.contains("ЗАКЛЮЧЕНИЕ"), "{xml}");
}
