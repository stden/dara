#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use dara_rag::{
    chunk_markdown, deterministic_point_id, ApiKey, ChunkConfig, CollectionName, DistanceMetric,
    DocPath, Embedder, OllamaEmbedder, OpenAiEmbedder, PointId, QdrantClient, QdrantPoint,
    RagError,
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

    let security_doc = DocPath::from("docs/security.md");
    let chunks = chunk_markdown(&security_doc, md, &ChunkConfig::new(90, 20));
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

    let id1 = deterministic_point_id(&security_doc, 0, &chunks[0].text);
    let id2 = deterministic_point_id(&security_doc, 0, &chunks[0].text);
    let id_changed = deterministic_point_id(&security_doc, 0, "edited paragraph");
    assert_eq!(id1, id2);
    assert_ne!(id1, id_changed);
    assert_eq!(id1.to_string(), id1.as_uuid().to_string());
    assert_eq!(
        chunks[0].content_hash.as_ref(),
        chunks[0].content_hash.as_str()
    );
    assert_eq!(
        chunks[0].content_hash.to_string(),
        chunks[0].content_hash.as_str()
    );
    assert_eq!(security_doc.as_ref(), "docs/security.md");
    assert_eq!(DocPath::from("d".to_string()).as_str(), "d");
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
    let runbook_doc = DocPath::from("docs/runbook.md");
    let acme_col = CollectionName::from("acme_docs");
    assert_eq!(acme_col.as_ref(), "acme_docs");
    assert_eq!(CollectionName::from("c".to_string()).as_str(), "c");
    let cfg = ChunkConfig::default();
    let v1_chunks = chunk_markdown(&runbook_doc, doc_v1, &cfg);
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
        .ensure_collection(&acme_col, 3, DistanceMetric::Cosine)
        .await
        .unwrap();
    assert!(created);

    let mut meta = BTreeMap::new();
    meta.insert("env".to_string(), "staging".to_string());
    let stats = qdrant
        .index_document(&acme_col, &runbook_doc, doc_v1, &meta, &cfg, &embedder)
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
        .search(&acme_col, "second section", &embedder, 3, Some(0.5))
        .await
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].doc_path, runbook_doc);
    assert_eq!(
        hits[0].metadata.get("env").map(String::as_str),
        Some("staging")
    );
}

#[test]
fn chunker_covers_plain_text_fences_empty_sections_and_natural_breaks() {
    // Plain text without any markdown headings
    let plain = "First plain sentence without markdown headings.\nSecond line here.";
    let plain_chunks = chunk_markdown(
        &DocPath::from("docs/plain.txt"),
        plain,
        &ChunkConfig::default(),
    );
    assert_eq!(plain_chunks.len(), 1);
    assert!(plain_chunks[0].headings.is_empty());

    // Empty heading body, fenced # comment (``` and ~~~), empty document
    assert!(chunk_markdown(
        &DocPath::from("docs/empty.md"),
        "   \n\n  ",
        &ChunkConfig::default()
    )
    .is_empty());
    let fenced = "\
# Top
## EmptySub

## RealSection

```bash
# Not a heading inside backtick fence
```

~~~txt
# Also not a heading inside tilde fence
~~~

Done.
";
    let fenced_chunks = chunk_markdown(
        &DocPath::from("docs/fenced.md"),
        fenced,
        &ChunkConfig::default(),
    );
    assert_eq!(fenced_chunks.len(), 1);
    assert_eq!(
        fenced_chunks[0].headings,
        vec!["# Top".to_string(), "## RealSection".to_string()]
    );

    // Split by newline (line >= 32 chars so min_break..hard_end contains '\n'), whitespace, pure whitespace slice, and hard split
    let clamped = ChunkConfig::new(20, 200);
    assert!(clamped.overlap_chars < clamped.max_chars);

    let nl_text = format!("{}\n{}", "a".repeat(26), "b".repeat(26));
    let nl_chunks = chunk_markdown(
        &DocPath::from("docs/nl.txt"),
        &nl_text,
        &ChunkConfig::new(36, 4),
    );
    assert!(nl_chunks.len() >= 2);

    let ws_space_pad = format!("{}{}{}", "a".repeat(32), " ".repeat(64), "b".repeat(32));
    let pad_chunks = chunk_markdown(
        &DocPath::from("docs/pad.txt"),
        &ws_space_pad,
        &ChunkConfig::new(32, 0),
    );
    assert_eq!(pad_chunks.len(), 2);

    assert!(ApiKey::try_new("valid-key").unwrap().as_str() == "valid-key");

    let ws_text = "wordone wordtwo wordthree wordfour wordfive wordsix wordseven words";
    let ws_chunks = chunk_markdown(
        &DocPath::from("docs/ws.txt"),
        ws_text,
        &ChunkConfig::new(36, 4),
    );
    assert!(ws_chunks.len() >= 2);

    let solid_text = "a".repeat(250);
    let solid_chunks = chunk_markdown(
        &DocPath::from("docs/solid.txt"),
        &solid_text,
        &ChunkConfig::new(80, 10),
    );
    assert!(solid_chunks.len() >= 3);
}

struct EmptyBatchMockEmbedder;

impl Embedder for EmptyBatchMockEmbedder {
    fn embed_batch<'a>(
        &'a self,
        _texts: &'a [String],
    ) -> dara_rag::EmbedFuture<'a, Result<Vec<Vec<f32>>, dara_rag::RagError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
}

#[tokio::test]
async fn rag_clients_cover_errors_empty_batches_pagination_and_reindexing() {
    use wiremock::matchers::{body_partial_json, header};

    let mock = MockServer::start().await;

    // Invalid config headers and ApiKey newtype checks
    assert!(ApiKey::try_new("   ").is_err());
    let valid_api_key = ApiKey::try_new("valid-key").unwrap();
    assert!(format!("{valid_api_key:?}").contains("[REDACTED]"));
    assert!(OpenAiEmbedder::try_new(mock.uri(), Some("bad\nkey"), "m").is_err());
    assert!(QdrantClient::try_new(mock.uri(), Some("bad\nkey")).is_err());

    // Embedder empty batches & error cases
    let openai_no_key = OpenAiEmbedder::try_new(mock.uri(), None, "m").unwrap();
    assert!(openai_no_key.embed_batch(&[]).await.unwrap().is_empty());
    let ollama = OllamaEmbedder::try_new(mock.uri(), "m").unwrap();
    assert!(ollama.embed_batch(&[]).await.unwrap().is_empty());
    assert!(EmptyBatchMockEmbedder.embed_one("hi").await.is_err());

    Mock::given(method("POST"))
        .and(path("/v1/embeddings"))
        .respond_with(ResponseTemplate::new(500).set_body_string("upstream err"))
        .up_to_n_times(1)
        .mount(&mock)
        .await;
    assert!(openai_no_key.embed_batch(&["a".to_string()]).await.is_err());

    Mock::given(method("POST"))
        .and(path("/v1/embeddings"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [{ "index": 0, "embedding": [0.1, 0.2] }]
        })))
        .mount(&mock)
        .await;
    assert!(openai_no_key
        .embed_batch(&["a".to_string(), "b".to_string()])
        .await
        .is_err());

    Mock::given(method("POST"))
        .and(path("/api/embed"))
        .respond_with(ResponseTemplate::new(500).set_body_string("ollama down"))
        .up_to_n_times(1)
        .mount(&mock)
        .await;
    assert!(ollama.embed_one("hi").await.is_err());

    Mock::given(method("POST"))
        .and(path("/api/embed"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "embeddings": [[0.1, 0.2], [0.3, 0.4]]
        })))
        .up_to_n_times(1)
        .mount(&mock)
        .await;
    assert!(ollama.embed_one("hi").await.is_err());

    // Qdrant client with valid api-key header
    let qdrant = QdrantClient::try_new(mock.uri(), Some("synthetic-qdrant-key")).unwrap();

    // ensure_collection: 200 -> Ok(false), 500 -> Err
    Mock::given(method("GET"))
        .and(path("/collections/exists_col"))
        .and(header("api-key", "synthetic-qdrant-key"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"status": "ok"})))
        .mount(&mock)
        .await;
    let exists_col = CollectionName::from("exists_col");
    let err_col = CollectionName::from("err_col");
    let paged_col = CollectionName::from("paged_col");
    let cycle_col = CollectionName::from("cycle_col");
    let same_col = CollectionName::from("same_col");

    assert!(!qdrant
        .ensure_collection(&exists_col, 3, DistanceMetric::Dot)
        .await
        .unwrap());

    Mock::given(method("GET"))
        .and(path("/collections/err_col"))
        .respond_with(ResponseTemplate::new(500).set_body_string("boom"))
        .mount(&mock)
        .await;
    assert!(qdrant
        .ensure_collection(&err_col, 3, DistanceMetric::Euclid)
        .await
        .is_err());

    // Empty upsert & delete early returns
    qdrant.upsert_points(&exists_col, &[]).await.unwrap();
    qdrant.delete_points(&exists_col, &[]).await.unwrap();

    // Multi-page scroll pagination (page 1 -> cursor-2 -> null)
    let id1 = PointId::from(uuid::Uuid::new_v4());
    let id2 = PointId::from(uuid::Uuid::new_v4());
    Mock::given(method("POST"))
        .and(path("/collections/paged_col/points/scroll"))
        .and(body_partial_json(json!({ "offset": "cursor-2" })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "result": {
                "points": [{ "id": id2 }],
                "next_page_offset": null
            }
        })))
        .mount(&mock)
        .await;
    Mock::given(method("POST"))
        .and(path("/collections/paged_col/points/scroll"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "result": {
                "points": [{ "id": id1 }],
                "next_page_offset": "cursor-2"
            }
        })))
        .mount(&mock)
        .await;
    let scrolled = qdrant
        .existing_point_ids_for_doc(&paged_col, &DocPath::from("docs/paged.md"))
        .await
        .unwrap();
    assert_eq!(scrolled.len(), 2);
    assert!(scrolled.contains(&id1));
    assert!(scrolled.contains(&id2));

    // Duplicate-offset cycle guard breaks safely after receiving repeated cursor
    let id3 = PointId::from(uuid::Uuid::new_v4());
    Mock::given(method("POST"))
        .and(path("/collections/cycle_col/points/scroll"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "result": {
                "points": [{ "id": id3 }],
                "next_page_offset": "stuck-cursor"
            }
        })))
        .up_to_n_times(2)
        .expect(2)
        .mount(&mock)
        .await;
    let cyc = qdrant
        .existing_point_ids_for_doc(&cycle_col, &DocPath::from("docs/cyc.md"))
        .await
        .unwrap();
    assert_eq!(cyc.len(), 1);

    // Zero-change idempotent re-index (neither upsert nor delete called)
    let doc = "# Same\n\nUnchanged paragraph.";
    let same_doc = DocPath::from("docs/same.md");
    let unchanged_chunks = chunk_markdown(&same_doc, doc, &ChunkConfig::default());
    Mock::given(method("POST"))
        .and(path("/collections/same_col/points/scroll"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "result": {
                "points": [{ "id": unchanged_chunks[0].point_id }]
            }
        })))
        .mount(&mock)
        .await;
    let stats = qdrant
        .index_document(
            &same_col,
            &same_doc,
            doc,
            &BTreeMap::new(),
            &ChunkConfig::default(),
            &EmptyBatchMockEmbedder,
        )
        .await
        .unwrap();
    assert_eq!(stats.unchanged_chunks, 1);
    assert_eq!(stats.upserted_chunks, 0);
    assert_eq!(stats.deleted_stale_points, 0);

    // Search with score_threshold: None and HTTP 500 Qdrant error
    Mock::given(method("POST"))
        .and(path("/api/embed"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "embeddings": [[0.5, 0.5]]
        })))
        .mount(&mock)
        .await;
    Mock::given(method("POST"))
        .and(path("/collections/same_col/points/search"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "result": [] })))
        .up_to_n_times(1)
        .mount(&mock)
        .await;
    assert!(qdrant
        .search(&same_col, "query", &ollama, 0, None)
        .await
        .unwrap()
        .is_empty());

    Mock::given(method("POST"))
        .and(path("/collections/same_col/points/search"))
        .respond_with(ResponseTemplate::new(500).set_body_string("search err"))
        .mount(&mock)
        .await;
    assert!(qdrant
        .search(&same_col, "query", &ollama, 2, None)
        .await
        .is_err());
}

struct FailingEmbedder;

impl Embedder for FailingEmbedder {
    fn embed_batch<'a>(
        &'a self,
        _texts: &'a [String],
    ) -> dara_rag::EmbedFuture<'a, Result<Vec<Vec<f32>>, RagError>> {
        Box::pin(async { Err(RagError::Embedding("mock failure".to_string())) })
    }
}

#[tokio::test]
async fn rag_covers_chunk_overlap_edge_and_http_error_propagation_regions() {
    // chunker: overlap >= natural break distance so next_start <= start triggers
    let overlap_chunks = chunk_markdown(
        &DocPath::from("docs/overlap.txt"),
        "abcdefghij\nklmnopqrstuvwxyz0123456789",
        &ChunkConfig::new(20, 15),
    );
    assert!(overlap_chunks.len() >= 2);

    // Invalid header value in OpenAiEmbedder
    assert!(OpenAiEmbedder::try_new(
        "https://api.example.test",
        Some("bad\nkey"),
        "text-embedding-3-small",
    )
    .is_err());

    // Bind then drop an ephemeral port so connect() fails immediately
    let unused_port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let dead_url = format!("http://127.0.0.1:{unused_port}");

    let openai_dead = OpenAiEmbedder::try_new(&dead_url, Some("k"), "m").unwrap();
    assert!(openai_dead.embed_one("hi").await.is_err());

    let ollama_dead = OllamaEmbedder::try_new(&dead_url, "m").unwrap();
    assert!(ollama_dead.embed_one("hi").await.is_err());

    let dead_qdrant = QdrantClient::try_new(&dead_url, None).unwrap();
    let col = CollectionName::from("err_col");
    let doc = DocPath::from("docs/err.md");
    assert!(dead_qdrant
        .ensure_collection(&col, 3, DistanceMetric::Cosine)
        .await
        .is_err());
    assert!(dead_qdrant
        .existing_point_ids_for_doc(&col, &doc)
        .await
        .is_err());
    let sample_pt = QdrantPoint {
        id: PointId::from(uuid::Uuid::new_v4()),
        vector: vec![0.1, 0.2, 0.3],
        payload: json!({}),
    };
    assert!(dead_qdrant
        .upsert_points(&col, std::slice::from_ref(&sample_pt))
        .await
        .is_err());
    assert!(dead_qdrant
        .delete_points(&col, &[sample_pt.id])
        .await
        .is_err());
    assert!(dead_qdrant
        .index_document(
            &col,
            &doc,
            "hello",
            &BTreeMap::new(),
            &ChunkConfig::default(),
            &FailingEmbedder,
        )
        .await
        .is_err());

    // Malformed 200 JSON responses & HTTP 500 error propagation via wiremock
    let mock = MockServer::start().await;
    let openai_bad = OpenAiEmbedder::try_new(mock.uri(), Some("k"), "m").unwrap();
    let ollama_bad = OllamaEmbedder::try_new(mock.uri(), "m").unwrap();

    Mock::given(method("POST"))
        .and(path("/v1/embeddings"))
        .respond_with(ResponseTemplate::new(200).set_body_string("{not-json"))
        .mount(&mock)
        .await;
    assert!(openai_bad.embed_one("hi").await.is_err());

    Mock::given(method("POST"))
        .and(path("/api/embed"))
        .respond_with(ResponseTemplate::new(200).set_body_string("{not-json"))
        .up_to_n_times(1)
        .mount(&mock)
        .await;
    assert!(ollama_bad.embed_one("hi").await.is_err());

    // Valid ollama response for dead_qdrant.search and FailingEmbedder for search error
    Mock::given(method("POST"))
        .and(path("/api/embed"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "embeddings": [[0.1, 0.2, 0.3]]
        })))
        .mount(&mock)
        .await;
    assert!(dead_qdrant
        .search(&col, "q", &ollama_bad, 1, None)
        .await
        .is_err());
    assert!(dead_qdrant
        .search(&col, "q", &FailingEmbedder, 1, None)
        .await
        .is_err());

    let qdrant = QdrantClient::try_new(mock.uri(), None).unwrap();

    // ensure_collection: GET returns 404 then PUT fails on transport (listener closes after first request)
    let once_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let once_addr = once_listener.local_addr().unwrap();
    let server_task = tokio::spawn(async move {
        if let Ok((mut sock, _)) = once_listener.accept().await {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let mut buf = [0u8; 512];
            let _ = sock.read(&mut buf).await;
            let _ = sock
                .write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await;
        }
    });
    let once_qdrant = QdrantClient::try_new(format!("http://{once_addr}"), None).unwrap();
    assert!(once_qdrant
        .ensure_collection(&col, 3, DistanceMetric::Cosine)
        .await
        .is_err());
    let _ = server_task.await;

    // ensure_collection: GET 404 -> PUT 500
    Mock::given(method("GET"))
        .and(path("/collections/err_col"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&mock)
        .await;
    Mock::given(method("PUT"))
        .and(path("/collections/err_col"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&mock)
        .await;
    assert!(qdrant
        .ensure_collection(&col, 3, DistanceMetric::Cosine)
        .await
        .is_err());

    // upsert_points 500 & delete_points 500
    Mock::given(method("PUT"))
        .and(path("/collections/err_col/points"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&mock)
        .await;
    assert!(qdrant
        .upsert_points(&col, std::slice::from_ref(&sample_pt))
        .await
        .is_err());

    Mock::given(method("POST"))
        .and(path("/collections/err_col/points/delete"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&mock)
        .await;
    assert!(qdrant.delete_points(&col, &[sample_pt.id]).await.is_err());

    // existing_point_ids_for_doc 500 and invalid JSON
    Mock::given(method("POST"))
        .and(path("/collections/err_col/points/scroll"))
        .respond_with(ResponseTemplate::new(500))
        .up_to_n_times(1)
        .mount(&mock)
        .await;
    assert!(qdrant.existing_point_ids_for_doc(&col, &doc).await.is_err());

    Mock::given(method("POST"))
        .and(path("/collections/err_col/points/scroll"))
        .respond_with(ResponseTemplate::new(200).set_body_string("{not-json"))
        .up_to_n_times(1)
        .mount(&mock)
        .await;
    assert!(qdrant.existing_point_ids_for_doc(&col, &doc).await.is_err());

    // search 200 invalid JSON
    Mock::given(method("POST"))
        .and(path("/collections/err_col/points/search"))
        .respond_with(ResponseTemplate::new(200).set_body_string("{not-json"))
        .mount(&mock)
        .await;
    assert!(qdrant
        .search(&col, "q", &ollama_bad, 1, None)
        .await
        .is_err());

    // index_document failing on embed_batch, failing on upsert, and failing on delete_points
    Mock::given(method("POST"))
        .and(path("/collections/err_col/points/scroll"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "result": { "points": [{ "id": sample_pt.id }] }
        })))
        .mount(&mock)
        .await;
    assert!(qdrant
        .index_document(
            &col,
            &doc,
            "new content",
            &BTreeMap::new(),
            &ChunkConfig::default(),
            &FailingEmbedder,
        )
        .await
        .is_err());
    assert!(qdrant
        .index_document(
            &col,
            &doc,
            "new content",
            &BTreeMap::new(),
            &ChunkConfig::default(),
            &ollama_bad,
        )
        .await
        .is_err());

    let empty_doc = "   ";
    assert!(qdrant
        .index_document(
            &col,
            &doc,
            empty_doc,
            &BTreeMap::new(),
            &ChunkConfig::default(),
            &ollama_bad,
        )
        .await
        .is_err());
}
