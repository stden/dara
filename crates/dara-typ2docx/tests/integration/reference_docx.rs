#[test]
fn reference_docx_is_returned_byte_for_byte() {
    let fx = Fixture::new("= Этот Typst не должен попасть в DOCX\n");
    let reference_path = fx.root().join("reference.docx");
    let reference_bytes = b"PK\x03\x04exact reference docx bytes";
    std::fs::write(&reference_path, reference_bytes).unwrap();

    let artifacts = compile(CompileOptions {
        project_root: fx.root().to_path_buf(),
        entry: fx.entry(),
        reference_docx: Some("reference.docx".into()),
        engine: Default::default(),
        metadata: Default::default(),
    })
    .expect("reference DOCX должен читаться напрямую");

    assert_eq!(artifacts.docx, reference_bytes);
    assert!(artifacts.warnings.is_empty());
}
