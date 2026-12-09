#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::hint::black_box;

use criterion::{criterion_group, criterion_main, Criterion};
use dara_rag::{chunk_markdown, deterministic_point_id, ChunkConfig, DocPath};

fn bench_rag(c: &mut Criterion) {
    let doc = "# Acme Architecture\n\n\
        Operators configure Remote MCP OAuth and Qdrant RAG collections cleanly.\n\n\
        ## Indexing Pipeline\n\n\
        Every Markdown section preserves heading hierarchy with configurable overlap.\n";
    let path = DocPath::from("docs/architecture.md");
    let cfg = ChunkConfig::new(120, 20);

    c.bench_function("chunk_markdown", |b| {
        b.iter(|| chunk_markdown(black_box(&path), black_box(doc), black_box(&cfg)))
    });
    c.bench_function("deterministic_point_id_uuid_v5", |b| {
        b.iter(|| deterministic_point_id(black_box(&path), black_box(0), black_box(doc)))
    });
}

criterion_group!(benches, bench_rag);
criterion_main!(benches);
