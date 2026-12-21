# dara-rag

Retrieval-Augmented Generation (RAG) building blocks in pure Rust:

- **Structural Markdown & text chunker** (`ChunkConfig`, `chunk_markdown`) preserving heading breadcrumbs and configurable character overlap
- **`Embedder` trait** with `OpenAiEmbedder` (`/v1/embeddings`) and `OllamaEmbedder` (`/api/embed`)
- **Deterministic UUID v5 point IDs** derived from `doc_path + chunk_index + sha256(text)`
- **Idempotent Qdrant REST client** (`QdrantClient`) updating only modified chunks and pruning removed chunks on re-index

## Example

```rust
use dara_rag::{ChunkConfig, chunk_markdown, deterministic_point_id};

let markdown = "# Handbook\n\n## Onboarding\n\nWelcome to Acme engineering.";
let chunks = chunk_markdown("docs/handbook.md", markdown, &ChunkConfig::default());

assert_eq!(chunks.len(), 1);
assert_eq!(chunks[0].headings, vec!["# Handbook", "## Onboarding"]);

let id_a = deterministic_point_id("docs/handbook.md", 0, &chunks[0].text);
let id_b = deterministic_point_id("docs/handbook.md", 0, &chunks[0].text);
assert_eq!(id_a, id_b);
```
