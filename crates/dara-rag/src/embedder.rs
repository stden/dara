//! Async [`Embedder`] trait with OpenAI-compatible (`/v1/embeddings`) and Ollama (`/api/embed`) clients.

use std::{fmt, future::Future, pin::Pin, time::Duration};

use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Validated non-empty API key safe for HTTP request headers, with redacted [`fmt::Debug`].
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey {
    raw: String,
    header: HeaderValue,
    bearer: HeaderValue,
}

fn parse_header_val(s: &str) -> Result<HeaderValue, RagError> {
    HeaderValue::from_str(s).map_err(|e| RagError::InvalidConfig(e.to_string()))
}

impl ApiKey {
    /// Validate and construct an [`ApiKey`] suitable for HTTP headers.
    pub fn try_new(raw: &str) -> Result<Self, RagError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(RagError::InvalidConfig(
                "API key cannot be empty".to_string(),
            ));
        }
        let header = parse_header_val(trimmed)?;
        parse_header_val(&format!("Bearer {trimmed}")).map(|bearer| Self {
            raw: trimmed.to_string(),
            header,
            bearer,
        })
    }

    /// Borrow the raw secret key slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.raw
    }

    /// Clone the validated HTTP [`HeaderValue`] (`<key>`).
    #[must_use]
    pub fn header_value(&self) -> HeaderValue {
        self.header.clone()
    }

    /// Clone the validated HTTP `Authorization` [`HeaderValue`] (`Bearer <key>`).
    #[must_use]
    pub fn bearer_header_value(&self) -> HeaderValue {
        self.bearer.clone()
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiKey([REDACTED])")
    }
}

/// Boxed future returned by [`Embedder`] implementations.
pub type EmbedFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Errors returned by embedders and Qdrant indexing operations.
#[derive(Debug, Error)]
pub enum RagError {
    #[error("HTTP transport error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("embedding provider error: {0}")]
    Embedding(String),
    #[error("Qdrant API error (HTTP {status}): {message}")]
    Qdrant { status: u16, message: String },
    #[error("invalid configuration: {0}")]
    InvalidConfig(String),
}

/// Async text embedding provider producing dense `f32` vectors.
pub trait Embedder: Send + Sync {
    /// Embed a batch of texts in order.
    fn embed_batch<'a>(
        &'a self,
        texts: &'a [String],
    ) -> EmbedFuture<'a, Result<Vec<Vec<f32>>, RagError>>;

    /// Embed a single query or chunk string.
    fn embed_one<'a>(&'a self, text: &'a str) -> EmbedFuture<'a, Result<Vec<f32>, RagError>> {
        Box::pin(async move {
            let inputs = vec![text.to_string()];
            let mut batch = self.embed_batch(&inputs).await?;
            batch
                .pop()
                .ok_or_else(|| RagError::Embedding("empty embedding batch response".to_string()))
        })
    }
}

/// OpenAI-compatible HTTP embedder calling `POST {base_url}/v1/embeddings`.
#[derive(Clone)]
pub struct OpenAiEmbedder {
    http: reqwest::Client,
    base_url: String,
    model: String,
}

impl OpenAiEmbedder {
    /// Construct an [`OpenAiEmbedder`] (for example `base_url = "https://api.openai.com"`).
    pub fn try_new(
        base_url: impl Into<String>,
        api_key: Option<&str>,
        model: impl Into<String>,
    ) -> Result<Self, RagError> {
        Self::try_new_inner(base_url.into(), api_key, model.into())
    }

    fn try_new_inner(
        base_url: String,
        api_key: Option<&str>,
        model: String,
    ) -> Result<Self, RagError> {
        let mut headers = HeaderMap::new();
        if let Some(key) = api_key.map(str::trim).filter(|k| !k.is_empty()) {
            let validated = ApiKey::try_new(key)?;
            headers.insert(AUTHORIZATION, validated.bearer_header_value());
        }
        let normalized_base = base_url.trim_end_matches('/').to_string();
        reqwest::Client::builder()
            .default_headers(headers)
            .timeout(Duration::from_secs(60))
            .build()
            .map(|http| Self {
                http,
                base_url: normalized_base,
                model,
            })
            .map_err(RagError::from)
    }
}

#[derive(Serialize)]
struct OpenAiEmbedRequest<'a> {
    model: &'a str,
    input: &'a [String],
}

#[derive(Deserialize)]
struct OpenAiEmbedResponse {
    data: Vec<OpenAiEmbedItem>,
}

#[derive(Deserialize)]
struct OpenAiEmbedItem {
    index: usize,
    embedding: Vec<f32>,
}

impl Embedder for OpenAiEmbedder {
    fn embed_batch<'a>(
        &'a self,
        texts: &'a [String],
    ) -> EmbedFuture<'a, Result<Vec<Vec<f32>>, RagError>> {
        Box::pin(async move {
            if texts.is_empty() {
                return Ok(Vec::new());
            }
            let url = format!("{}/v1/embeddings", self.base_url);
            let resp = self
                .http
                .post(&url)
                .json(&OpenAiEmbedRequest {
                    model: &self.model,
                    input: texts,
                })
                .send()
                .await?;
            if !resp.status().is_success() {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                return Err(RagError::Embedding(format!("HTTP {status}: {body}")));
            }
            let mut parsed: OpenAiEmbedResponse = resp.json().await?;
            if parsed.data.len() != texts.len() {
                return Err(RagError::Embedding(format!(
                    "expected {} embeddings, received {}",
                    texts.len(),
                    parsed.data.len()
                )));
            }
            parsed.data.sort_by_key(|item| item.index);
            Ok(parsed.data.into_iter().map(|i| i.embedding).collect())
        })
    }
}

/// Ollama HTTP embedder calling `POST {base_url}/api/embed`.
#[derive(Clone)]
pub struct OllamaEmbedder {
    http: reqwest::Client,
    base_url: String,
    model: String,
}

impl OllamaEmbedder {
    /// Construct an [`OllamaEmbedder`] (for example `base_url = "http://127.0.0.1:11434"`).
    pub fn try_new(
        base_url: impl Into<String>,
        model: impl Into<String>,
    ) -> Result<Self, RagError> {
        Self::try_new_inner(base_url.into(), model.into())
    }

    fn try_new_inner(base_url: String, model: String) -> Result<Self, RagError> {
        let normalized_base = base_url.trim_end_matches('/').to_string();
        reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .build()
            .map(|http| Self {
                http,
                base_url: normalized_base,
                model,
            })
            .map_err(RagError::from)
    }
}

#[derive(Serialize)]
struct OllamaEmbedRequest<'a> {
    model: &'a str,
    input: &'a [String],
}

#[derive(Deserialize)]
struct OllamaEmbedResponse {
    embeddings: Vec<Vec<f32>>,
}

impl Embedder for OllamaEmbedder {
    fn embed_batch<'a>(
        &'a self,
        texts: &'a [String],
    ) -> EmbedFuture<'a, Result<Vec<Vec<f32>>, RagError>> {
        Box::pin(async move {
            if texts.is_empty() {
                return Ok(Vec::new());
            }
            let url = format!("{}/api/embed", self.base_url);
            let resp = self
                .http
                .post(&url)
                .json(&OllamaEmbedRequest {
                    model: &self.model,
                    input: texts,
                })
                .send()
                .await?;
            if !resp.status().is_success() {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                return Err(RagError::Embedding(format!("HTTP {status}: {body}")));
            }
            let parsed: OllamaEmbedResponse = resp.json().await?;
            if parsed.embeddings.len() != texts.len() {
                return Err(RagError::Embedding(format!(
                    "expected {} embeddings, received {}",
                    texts.len(),
                    parsed.embeddings.len()
                )));
            }
            Ok(parsed.embeddings)
        })
    }
}
