//! End-to-end Word package scenarios specified in Gherkin.

#![allow(clippy::expect_used)]

use std::io::Read;
use std::path::Path;

use cucumber::gherkin::Step;
use cucumber::{World, given, then, when};
use typ2docx::{CompileOptions, DocxEngine, compile};

#[derive(Debug, Default, World)]
struct CompileWorld {
    source: String,
    docx: Vec<u8>,
}

#[given("a Typst source:")]
fn given_typst_source(world: &mut CompileWorld, step: &Step) {
    world.source = step.docstring().expect("provide a Typst source").to_owned();
}

#[when("I compile it to Word")]
fn compile_manual(world: &mut CompileWorld) {
    let project = tempfile::tempdir().expect("create project");
    let entry = project.path().join("main.typ");
    std::fs::write(&entry, &world.source).expect("write Typst source");

    world.docx = compile(CompileOptions {
        project_root: project.path().to_path_buf(),
        entry,
        reference_docx: None,
        engine: DocxEngine::Manual,
        metadata: Default::default(),
    })
    .expect("compile Typst source")
    .docx;
}

#[then(regex = r#"^(\S+\.xml) contains "(.+)"$"#)]
fn assert_part_contains(world: &mut CompileWorld, part_name: String, needle: String) {
    let mut zip =
        zip::ZipArchive::new(std::io::Cursor::new(&world.docx)).expect("open Word package");
    let mut part = zip.by_name(&part_name).expect("open expected package part");
    let mut xml = String::new();
    part.read_to_string(&mut xml).expect("read package part");
    assert!(xml.contains(&needle), "{part_name} lacks {needle}: {xml}");
}

fn main() {
    let features = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/features");
    futures::executor::block_on(CompileWorld::run(features));
}
