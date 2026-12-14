#![forbid(unsafe_code)]
//! Structural Markdown chunking, OpenAI/Ollama HTTP embeddings, deterministic
//! UUID v5 point identifiers, and idempotent Qdrant REST indexing and search.

pub mod chunker;
pub mod embedder;
pub mod qdrant;

pub use chunker::{
    chunk_markdown, content_sha256, deterministic_point_id, ChunkConfig, ContentHash, DocPath,
    DocumentChunk, PointId, DARA_RAG_NAMESPACE,
};
pub use embedder::{ApiKey, EmbedFuture, Embedder, OllamaEmbedder, OpenAiEmbedder, RagError};
pub use qdrant::{
    CollectionName, DistanceMetric, IndexStats, NextPageOffset, QdrantClient, QdrantPoint,
    ScoredChunk,
};
