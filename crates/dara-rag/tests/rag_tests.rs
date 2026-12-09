#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use dara_rag::{
    chunk_markdown, deterministic_point_id, ChunkConfig, DistanceMetric, Embedder, OllamaEmbedder,
    OpenAiEmbedder, QdrantClient,
};
use serde_json::json;
use wiremock::{
    matchers::{method, path},
    Mock, MockServer, ResponseTemplate,
};

#[test]
fn markdown_chunker_preserves_headings_overlap_and_deterministic_uuid_v5() {
    let md = "\
# Acme Platform Guide

## Authentication

All API calls require OAuth 2.1 PKCE S256 tokens issued by auth.example.test.

### Rotation Rules

Refresh tokens rotate on every exchange and revoke the lineage on replay.
";

    let chunks = chunk_markdown("docs/security.md", md, &ChunkConfig::new(90, 20));
    assert!(chunks.len() >= 2);
    assert_eq!(
        chunks[0].headings,
        vec!["# Acme Platform Guide", "## Authentication"]
    );
    assert!(chunks
        .last()
        .unwrap()
        .headings
        .contains(&"### Rotation Rules".to_string()));

    let id1 = deterministic_point_id("docs/security.md", 0, &chunks[0].text);
    let id2 = deterministic_point_id("docs/security.md", 0, &chunks[0].text);
    let id_changed = deterministic_point_id("docs/security.md", 0, "edited paragraph");
    assert_eq!(id1, id2);
    assert_ne!(id1, id_changed);
}

#[tokio::test]
async fn openai_and_ollama_embedders_parse_responses() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path("/v1/embeddings"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [
                { "index": 1, "embedding": [0.4, 0.5, 0.6] },
                { "index": 0, "embedding": [0.1, 0.2, 0.3] }
            ]
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/api/embed"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "embeddings": [[0.7, 0.8, 0.9]]
        })))
        .mount(&server)
        .await;

    let openai = OpenAiEmbedder::try_new(
        server.uri(),
        Some("synthetic-key"),
        "text-embedding-3-small",
    )
    .unwrap();
    let vecs = openai
        .embed_batch(&["first".to_string(), "second".to_string()])
        .await
        .unwrap();
    assert_eq!(vecs[0], vec![0.1, 0.2, 0.3]);
    assert_eq!(vecs[1], vec![0.4, 0.5, 0.6]);

    let ollama = OllamaEmbedder::try_new(server.uri(), "nomic-embed-text").unwrap();
    let single = ollama.embed_one("hello").await.unwrap();
    assert_eq!(single, vec![0.7, 0.8, 0.9]);
}

#[tokio::test]
async fn idempotent_qdrant_indexing_skips_unchanged_chunks_and_prunes_stale_points() {
    let mock = MockServer::start().await;
    let doc_v1 = "# Runbook\n\n## Alpha\n\nFirst section.\n\n## Beta\n\nSecond section.";
    let cfg = ChunkConfig::default();
    let v1_chunks = chunk_markdown("docs/runbook.md", doc_v1, &cfg);
    assert_eq!(v1_chunks.len(), 2);

    // Collection check (404 -> PUT create)
    Mock::given(method("GET"))
        .and(path("/collections/acme_docs"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&mock)
        .await;
    Mock::given(method("PUT"))
        .and(path("/collections/acme_docs"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"result": true})))
        .mount(&mock)
        .await;

    // Scroll returns v1_chunks[0] as already indexed + one obsolete UUID to prune
    let stale_id = uuid::Uuid::new_v4();
    Mock::given(method("POST"))
        .and(path("/collections/acme_docs/points/scroll"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "result": {
                "points": [
                    { "id": v1_chunks[0].point_id },
                    { "id": stale_id }
                ]
            }
        })))
        .mount(&mock)
        .await;

    // Only 1 chunk (v1_chunks[1]) should be embedded and upserted!
    Mock::given(method("POST"))
        .and(path("/api/embed"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "embeddings": [[0.25, 0.5, 0.75]]
        })))
        .up_to_n_times(1)
        .expect(1)
        .mount(&mock)
        .await;
    Mock::given(method("PUT"))
        .and(path("/collections/acme_docs/points"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"status": "ok"})))
        .expect(1)
        .mount(&mock)
        .await;
    Mock::given(method("POST"))
        .and(path("/collections/acme_docs/points/delete"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"status": "ok"})))
        .expect(1)
        .mount(&mock)
        .await;
    Mock::given(method("POST"))
        .and(path("/collections/acme_docs/points/search"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "result": [{
                "id": v1_chunks[1].point_id,
                "score": 0.94,
                "payload": {
                    "doc_path": "docs/runbook.md",
                    "chunk_index": 1,
                    "headings": ["# Runbook", "## Beta"],
                    "text": v1_chunks[1].text,
                    "metadata": { "env": "staging" }
                }
            }]
        })))
        .mount(&mock)
        .await;

    let qdrant = QdrantClient::try_new(mock.uri(), None).unwrap();
    let embedder = OllamaEmbedder::try_new(mock.uri(), "nomic-embed-text").unwrap();

    let created = qdrant
        .ensure_collection("acme_docs", 3, DistanceMetric::Cosine)
        .await
        .unwrap();
    assert!(created);

    let mut meta = BTreeMap::new();
    meta.insert("env".to_string(), "staging".to_string());
    let stats = qdrant
        .index_document(
            "acme_docs",
            "docs/runbook.md",
            doc_v1,
            &meta,
            &cfg,
            &embedder,
        )
        .await
        .unwrap();

    assert_eq!(stats.total_chunks, 2);
    assert_eq!(stats.unchanged_chunks, 1);
    assert_eq!(stats.upserted_chunks, 1);
    assert_eq!(stats.deleted_stale_points, 1);

    Mock::given(method("POST"))
        .and(path("/api/embed"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "embeddings": [[0.25, 0.5, 0.75]]
        })))
        .mount(&mock)
        .await;
    let hits = qdrant
        .search("acme_docs", "second section", &embedder, 3, Some(0.5))
        .await
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].doc_path, "docs/runbook.md");
    assert_eq!(
        hits[0].metadata.get("env").map(String::as_str),
        Some("staging")
    );
}
