//! Exercises the installed command-line entry point with temporary files.

#![allow(clippy::expect_used)]

use std::io::Read;
use std::path::Path;
use std::process::Command;

fn typ2docx() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_typ2docx"));
    // The CLI's verbosity flags are defaults that RUST_LOG can override.
    command.env_remove("RUST_LOG");
    command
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
        project.path().join("main.typ"),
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
    let xml = document_xml(&project.path().join("document.docx"));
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

#[test]
fn compile_reports_missing_project_dir_and_unwritable_output_and_verbose_warnings() {
    // 1. Non-existent project directory (commands/compile.rs:30)
    let missing_dir = typ2docx()
        .arg("compile")
        .arg("/tmp/nonexistent-typ2docx-project-xyz")
        .output()
        .expect("run compiler");
    assert!(!missing_dir.status.success());

    // 2. Unwritable output path (commands/compile.rs:58) + -v (main.rs:83)
    let project = tempfile::tempdir().expect("create project");
    std::fs::write(project.path().join("main.typ"), "= Заголовок\n\nТекст.").expect("write");
    let bad_out = typ2docx()
        .arg("compile")
        .arg(project.path())
        .args(["-v", "--output"])
        .arg(project.path().join("no_such_dir/out.docx"))
        .output()
        .expect("run compiler");
    assert!(!bad_out.status.success());

    // 3. Unknown font triggers Typst layout warning (commands/compile.rs:62) + -vv (main.rs:84)
    let warn_proj = tempfile::tempdir().expect("create project");
    std::fs::write(
        warn_proj.path().join("main.typ"),
        "#set text(font: \"NonExistentAcmeFontXYZ\")\n= Тест\n\nТекст.",
    )
    .expect("write warn");
    let ok_out = warn_proj.path().join("out.docx");
    let warn_run = typ2docx()
        .arg("compile")
        .arg(warn_proj.path())
        .args(["-vv", "--output"])
        .arg(&ok_out)
        .output()
        .expect("run compiler");
    assert!(
        warn_run.status.success(),
        "{}",
        String::from_utf8_lossy(&warn_run.stderr)
    );
    let stderr = String::from_utf8_lossy(&warn_run.stderr);
    assert!(
        stderr
            .lines()
            .any(|line| line.contains("INFO") && line.contains("out.docx")),
        "expected the verbose output path in stderr: {stderr}"
    );
    assert!(
        stderr.contains("typst:"),
        "expected warning in stderr: {stderr}"
    );

    // 4. Invalid Typst syntax triggers compile error (commands/compile.rs:55)
    let broken_proj = tempfile::tempdir().expect("create broken project");
    std::fs::write(broken_proj.path().join("main.typ"), "#broken_unknown_fn(").expect("write bad");
    let broken_run = typ2docx()
        .arg("compile")
        .arg(broken_proj.path())
        .output()
        .expect("run compiler on invalid syntax");
    assert!(!broken_run.status.success());
}
