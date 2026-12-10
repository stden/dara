//! Lightweight Qdrant REST client supporting idempotent delta indexing and semantic search.

use std::{
    collections::{BTreeMap, HashSet},
    fmt,
    time::Duration,
};

use reqwest::header::HeaderMap;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{
    chunker::{chunk_markdown, ChunkConfig, DocPath, DocumentChunk, PointId},
    embedder::{ApiKey, Embedder, RagError},
};

/// Validated Qdrant collection name (`#[serde(transparent)]`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CollectionName(String);

impl CollectionName {
    /// Borrow the collection name slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for CollectionName {
    fn from(s: &str) -> Self {
        Self(s.to_string())
    }
}

impl From<String> for CollectionName {
    fn from(s: String) -> Self {
        Self(s)
    }
}

impl AsRef<str> for CollectionName {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for CollectionName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Cursor state returned by Qdrant `/points/scroll`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NextPageOffset {
    /// Scroll reached the final page.
    End,
    /// Additional results are available starting at `Cursor(Value)`.
    Cursor(Value),
}

impl NextPageOffset {
    #[must_use]
    fn from_raw(raw: Option<Value>) -> Self {
        match raw {
            None | Some(Value::Null) => Self::End,
            Some(cursor) => Self::Cursor(cursor),
        }
    }
}

/// Vector similarity metric configured on a Qdrant collection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DistanceMetric {
    #[default]
    Cosine,
    Dot,
    Euclid,
}

/// Single Qdrant vector point ready for upsert.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QdrantPoint {
    pub id: PointId,
    pub vector: Vec<f32>,
    pub payload: Value,
}

/// Summary of an idempotent [`QdrantClient::index_document`] run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct IndexStats {
    pub total_chunks: usize,
    pub unchanged_chunks: usize,
    pub upserted_chunks: usize,
    pub deleted_stale_points: usize,
}

/// Ranked semantic search match returned by [`QdrantClient::search`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScoredChunk {
    pub id: PointId,
    pub score: f32,
    pub doc_path: DocPath,
    pub chunk_index: usize,
    pub headings: Vec<String>,
    pub text: String,
    pub metadata: BTreeMap<String, String>,
}

/// Async Qdrant HTTP REST client (`http://127.0.0.1:6333` compatible).
#[derive(Clone)]
pub struct QdrantClient {
    http: reqwest::Client,
    base_url: String,
}

impl QdrantClient {
    /// Construct a [`QdrantClient`] with an optional `api-key` header.
    pub fn try_new(base_url: impl Into<String>, api_key: Option<&str>) -> Result<Self, RagError> {
        Self::try_new_inner(base_url.into(), api_key)
    }

    fn try_new_inner(base_url: String, api_key: Option<&str>) -> Result<Self, RagError> {
        let mut headers = HeaderMap::new();
        if let Some(key) = api_key.map(str::trim).filter(|k| !k.is_empty()) {
            let validated = ApiKey::try_new(key)?;
            headers.insert("api-key", validated.header_value());
        }
        let normalized_base = base_url.trim_end_matches('/').to_string();
        reqwest::Client::builder()
            .default_headers(headers)
            .timeout(Duration::from_secs(60))
            .build()
            .map(|http| Self {
                http,
                base_url: normalized_base,
            })
            .map_err(RagError::from)
    }

    /// Ensure `collection` exists with `vector_size` and `distance`.
    pub async fn ensure_collection(
        &self,
        collection: &CollectionName,
        vector_size: u64,
        distance: DistanceMetric,
    ) -> Result<bool, RagError> {
        let get_url = format!("{}/collections/{collection}", self.base_url);
        let check = self.http.get(&get_url).send().await?;
        if check.status().is_success() {
            return Ok(false);
        }
        if check.status().as_u16() != 404 {
            let status = check.status().as_u16();
            let message = check.text().await.unwrap_or_default();
            return Err(RagError::Qdrant { status, message });
        }

        let put_resp = self
            .http
            .put(&get_url)
            .json(&json!({
                "vectors": {
                    "size": vector_size,
                    "distance": distance,
                }
            }))
            .send()
            .await?;
        check_qdrant_status(put_resp).await?;
        Ok(true)
    }

    /// Fetch existing deterministic [`PointId`]s stored for `doc_path`.
    pub async fn existing_point_ids_for_doc(
        &self,
        collection: &CollectionName,
        doc_path: &DocPath,
    ) -> Result<HashSet<PointId>, RagError> {
        let url = format!("{}/collections/{collection}/points/scroll", self.base_url);
        let mut ids = HashSet::new();
        let mut offset = NextPageOffset::End;

        loop {
            let mut body = json!({
                "limit": 1000,
                "with_payload": false,
                "with_vector": false,
                "filter": {
                    "must": [{
                        "key": "doc_path",
                        "match": { "value": doc_path.as_str() }
                    }]
                }
            });
            if let NextPageOffset::Cursor(ref cur) = offset {
                body["offset"] = cur.clone();
            }

            let resp = self.http.post(&url).json(&body).send().await?;
            let resp = check_qdrant_status(resp).await?;
            let parsed: ScrollEnvelope = resp.json().await?;
            ids.extend(parsed.result.points.into_iter().map(|p| p.id));

            let next = NextPageOffset::from_raw(parsed.result.next_page_offset);
            match next {
                NextPageOffset::End => break,
                ref cur if cur == &offset => break,
                next_cursor => offset = next_cursor,
            }
        }

        Ok(ids)
    }

    /// Upsert points into `collection` (`wait=true`).
    pub async fn upsert_points(
        &self,
        collection: &CollectionName,
        points: &[QdrantPoint],
    ) -> Result<(), RagError> {
        if points.is_empty() {
            return Ok(());
        }
        let url = format!(
            "{}/collections/{collection}/points?wait=true",
            self.base_url
        );
        let resp = self
            .http
            .put(&url)
            .json(&json!({ "points": points }))
            .send()
            .await?;
        check_qdrant_status(resp).await?;
        Ok(())
    }

    /// Delete points by [`PointId`] from `collection` (`wait=true`).
    pub async fn delete_points(
        &self,
        collection: &CollectionName,
        ids: &[PointId],
    ) -> Result<(), RagError> {
        if ids.is_empty() {
            return Ok(());
        }
        let url = format!(
            "{}/collections/{collection}/points/delete?wait=true",
            self.base_url
        );
        let resp = self
            .http
            .post(&url)
            .json(&json!({ "points": ids }))
            .send()
            .await?;
        check_qdrant_status(resp).await?;
        Ok(())
    }

    /// Idempotently chunk, embed, and sync `document` into `collection`.
    ///
    /// Unchanged chunks (whose deterministic UUID v5 already exists in Qdrant) skip
    /// both embedding and upsert; stale points from older revisions of `doc_path` are deleted.
    pub async fn index_document(
        &self,
        collection: &CollectionName,
        doc_path: &DocPath,
        document: &str,
        metadata: &BTreeMap<String, String>,
        chunk_config: &ChunkConfig,
        embedder: &dyn Embedder,
    ) -> Result<IndexStats, RagError> {
        let chunks = chunk_markdown(doc_path, document, chunk_config);
        let existing_ids = self
            .existing_point_ids_for_doc(collection, doc_path)
            .await?;
        let desired_ids: HashSet<PointId> = chunks.iter().map(|c| c.point_id).collect();

        let to_upsert: Vec<&DocumentChunk> = chunks
            .iter()
            .filter(|c| !existing_ids.contains(&c.point_id))
            .collect();
        let stale_ids: Vec<PointId> = existing_ids.difference(&desired_ids).copied().collect();

        if !to_upsert.is_empty() {
            let texts: Vec<String> = to_upsert.iter().map(|c| c.text.clone()).collect();
            let vectors = embedder.embed_batch(&texts).await?;
            let points: Vec<QdrantPoint> = to_upsert
                .iter()
                .zip(vectors)
                .map(|(chunk, vector)| QdrantPoint {
                    id: chunk.point_id,
                    vector,
                    payload: json!({
                        "doc_path": chunk.doc_path,
                        "chunk_index": chunk.chunk_index,
                        "headings": chunk.headings,
                        "text": chunk.text,
                        "content_hash": chunk.content_hash,
                        "metadata": metadata,
                    }),
                })
                .collect();
            self.upsert_points(collection, &points).await?;
        }

        if !stale_ids.is_empty() {
            self.delete_points(collection, &stale_ids).await?;
        }

        Ok(IndexStats {
            total_chunks: chunks.len(),
            unchanged_chunks: chunks.len().saturating_sub(to_upsert.len()),
            upserted_chunks: to_upsert.len(),
            deleted_stale_points: stale_ids.len(),
        })
    }

    /// Perform semantic similarity search in `collection` for `query`.
    pub async fn search(
        &self,
        collection: &CollectionName,
        query: &str,
        embedder: &dyn Embedder,
        top_k: usize,
        score_threshold: Option<f32>,
    ) -> Result<Vec<ScoredChunk>, RagError> {
        let vector = embedder.embed_one(query).await?;
        let url = format!("{}/collections/{collection}/points/search", self.base_url);
        let mut body = json!({
            "vector": vector,
            "limit": top_k.max(1),
            "with_payload": true,
        });
        if let (Some(threshold), Some(obj)) = (score_threshold, body.as_object_mut()) {
            obj.insert("score_threshold".to_string(), json!(threshold));
        }

        let resp = self.http.post(&url).json(&body).send().await?;
        let resp = check_qdrant_status(resp).await?;
        let parsed: SearchEnvelope = resp.json().await?;
        Ok(parsed
            .result
            .into_iter()
            .map(|hit| ScoredChunk {
                id: hit.id,
                score: hit.score,
                doc_path: DocPath::from(hit.payload.doc_path),
                chunk_index: hit.payload.chunk_index,
                headings: hit.payload.headings,
                text: hit.payload.text,
                metadata: hit.payload.metadata,
            })
            .collect())
    }
}

async fn check_qdrant_status(resp: reqwest::Response) -> Result<reqwest::Response, RagError> {
    if resp.status().is_success() {
        Ok(resp)
    } else {
        let status = resp.status().as_u16();
        let message = resp.text().await.unwrap_or_default();
        Err(RagError::Qdrant { status, message })
    }
}

#[derive(Deserialize)]
struct ScrollEnvelope {
    result: ScrollResult,
}

#[derive(Deserialize)]
struct ScrollResult {
    points: Vec<IdOnly>,
    #[serde(default)]
    next_page_offset: Option<Value>,
}

#[derive(Deserialize)]
struct IdOnly {
    id: PointId,
}

#[derive(Deserialize)]
struct SearchEnvelope {
    result: Vec<SearchHit>,
}

#[derive(Deserialize)]
struct SearchHit {
    id: PointId,
    score: f32,
    payload: StoredPayload,
}

#[derive(Deserialize)]
struct StoredPayload {
    #[serde(default)]
    doc_path: String,
    #[serde(default)]
    chunk_index: usize,
    #[serde(default)]
    headings: Vec<String>,
    #[serde(default)]
    text: String,
    #[serde(default)]
    metadata: BTreeMap<String, String>,
}
