//! Exercises the installed command-line entry point with temporary files.

#![allow(clippy::expect_used)]

use std::io::Read;
use std::path::Path;
use std::process::Command;

fn typ2docx() -> Command {
    Command::new(env!("CARGO_BIN_EXE_typ2docx"))
}

fn document_xml(path: &Path) -> String {
    let file = std::fs::File::open(path).expect("open generated Word document");
    let mut zip = zip::ZipArchive::new(file).expect("open Word package");
    let mut xml = String::new();
    zip.by_name("word/document.xml")
        .expect("open document part")
        .read_to_string(&mut xml)
        .expect("read document XML");
    xml
}

#[test]
fn compile_writes_requested_docx_with_editable_math() {
    let project = tempfile::tempdir().expect("create project");
    let output_path = project.path().join("out.docx");
    std::fs::write(
        project.path().join("main.typ"),
        "= Введение\n\nПроверка компилятора.\n\n$ a / b $",
    )
    .expect("write project");

    let output = typ2docx()
        .arg("compile")
        .arg(project.path())
        .args(["--entry", "main.typ", "--output"])
        .arg(&output_path)
        .output()
        .expect("run compiler");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let xml = document_xml(&output_path);
    assert!(xml.contains("ВВЕДЕНИЕ"), "{xml}");
    assert!(xml.contains("Проверка компилятора."), "{xml}");
    assert!(xml.contains("<m:oMath>") && xml.contains("<m:f>"), "{xml}");
}

#[test]
fn docx_rust_engine_compiles_with_default_file_names() {
    let project = tempfile::tempdir().expect("create project");
    std::fs::write(
        project.path().join("VKR.typ"),
        "= Overview\n\nThis paragraph uses the DocxRust engine.",
    )
    .expect("write project");

    let output = typ2docx()
        .arg("compile")
        .arg(project.path())
        .args(["--engine", "docx-rust"])
        .output()
        .expect("run compiler");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let xml = document_xml(&project.path().join("VKR.docx"));
    assert!(xml.contains("Heading1"), "{xml}");
    assert!(
        xml.contains("This paragraph uses the DocxRust engine."),
        "{xml}"
    );
}

#[test]
fn compile_reports_missing_entry_before_writing_docx() {
    let project = tempfile::tempdir().expect("create project");
    let output_path = project.path().join("out.docx");

    let output = typ2docx()
        .arg("compile")
        .arg(project.path())
        .args(["--entry", "missing.typ", "--output"])
        .arg(&output_path)
        .output()
        .expect("run compiler");

    assert!(!output.status.success());
    assert!(!output_path.exists());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("missing.typ"), "{stderr}");
}
