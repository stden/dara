#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use typ2docx::{CompileOptions, DocMetadata, DocxEngine};

const SAMPLE_TYPST: &str = r#"#set document(title: "Benchmark Report", author: "Acme Team")

= Quarterly Engineering Report

This document exercises headings, *bold*, _italic_, lists, tables, and editable OMML math.

- Deterministic builds
- Zero unsafe code
- Full OOXML packaging

== Energy Equivalence

$ E = m c^2 + sum_(i=1)^n x_i^2 $

#table(
  columns: 3,
  [*Metric*], [*Q3*], [*Q4*],
  [Latency], [12ms], [9ms],
  [Coverage], [100%], [100%],
)
"#;

fn bench_typ2docx(c: &mut Criterion) {
    let tmp = tempfile::tempdir().unwrap();
    let entry = tmp.path().join("main.typ");
    std::fs::write(&entry, SAMPLE_TYPST).unwrap();

    let mut group = c.benchmark_group("typ2docx_compile");
    group.sample_size(10);

    group.bench_function("manual_engine", |b| {
        b.iter(|| {
            typ2docx::compile(black_box(CompileOptions {
                project_root: tmp.path().to_path_buf(),
                entry: entry.clone(),
                reference_docx: None,
                engine: DocxEngine::Manual,
                metadata: DocMetadata::default(),
            }))
            .unwrap()
        })
    });

    group.bench_function("docx_rust_engine", |b| {
        b.iter(|| {
            typ2docx::compile(black_box(CompileOptions {
                project_root: tmp.path().to_path_buf(),
                entry: entry.clone(),
                reference_docx: None,
                engine: DocxEngine::DocxRust,
                metadata: DocMetadata::default(),
            }))
            .unwrap()
        })
    });

    group.finish();
}

criterion_group!(benches, bench_typ2docx);
criterion_main!(benches);
