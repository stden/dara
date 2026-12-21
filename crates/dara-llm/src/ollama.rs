//! Ollama REST API client (`/api/chat` and `/api/tags`).

use std::time::Duration;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::types::{
    parse_http_base, ChatMessage, ChatRequest, ChatResponse, LlmError, LlmFuture, LlmProvider,
    TokenUsage,
};

/// Configuration for [`OllamaClient`].
#[derive(Debug, Clone)]
pub struct OllamaConfig {
    pub base_url: Url,
    pub timeout: Duration,
}

impl OllamaConfig {
    /// Validate an Ollama base URL (e.g., `http://127.0.0.1:11434`).
    pub fn try_new(base_url: &str) -> Result<Self, LlmError> {
        parse_http_base(base_url, "Ollama").map(|base_url| Self {
            base_url,
            timeout: Duration::from_secs(60),
        })
    }

    /// Override request timeout.
    #[must_use]
    pub const fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
}

#[derive(Serialize)]
struct OllamaOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    num_predict: Option<u32>,
}

#[derive(Serialize)]
struct OllamaChatPayload<'a> {
    model: &'a str,
    messages: &'a [ChatMessage],
    stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    format: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    options: Option<OllamaOptions>,
}

#[derive(Deserialize)]
struct OllamaChatReply {
    model: String,
    message: OllamaReplyMessage,
    #[serde(default)]
    prompt_eval_count: u64,
    #[serde(default)]
    eval_count: u64,
}

#[derive(Deserialize)]
struct OllamaReplyMessage {
    content: String,
}

#[derive(Deserialize)]
struct OllamaTagsReply {
    models: Vec<OllamaTagModel>,
}

#[derive(Deserialize)]
struct OllamaTagModel {
    name: String,
}

/// Async Ollama client implementing [`LlmProvider`].
#[derive(Clone)]
pub struct OllamaClient {
    config: OllamaConfig,
    http: reqwest::Client,
}

impl OllamaClient {
    /// Build an [`OllamaClient`] with a pooled `reqwest::Client`.
    pub fn try_new(config: OllamaConfig) -> Result<Self, LlmError> {
        reqwest::Client::builder()
            .timeout(config.timeout)
            .build()
            .map(|http| Self { config, http })
            .map_err(LlmError::from)
    }

    /// Discover installed Ollama model names via `GET /api/tags`.
    pub async fn list_models(&self) -> Result<Vec<String>, LlmError> {
        let url = format!(
            "{}/api/tags",
            self.config.base_url.as_str().trim_end_matches('/')
        );
        let resp = self.http.get(&url).send().await?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(LlmError::RemoteStatus {
                provider: "ollama".to_string(),
                status: status.as_u16(),
                body,
            });
        }
        let parsed: OllamaTagsReply = resp.json().await.map_err(|e| LlmError::InvalidResponse {
            provider: "ollama".to_string(),
            reason: e.to_string(),
        })?;
        Ok(parsed.models.into_iter().map(|m| m.name).collect())
    }
}

impl LlmProvider for OllamaClient {
    fn provider_name(&self) -> &str {
        "ollama"
    }

    fn chat<'a>(&'a self, req: &'a ChatRequest) -> LlmFuture<'a, Result<ChatResponse, LlmError>> {
        Box::pin(async move {
            let url = format!(
                "{}/api/chat",
                self.config.base_url.as_str().trim_end_matches('/')
            );
            let options =
                (req.temperature.is_some() || req.max_tokens.is_some()).then_some(OllamaOptions {
                    temperature: req.temperature,
                    num_predict: req.max_tokens,
                });
            let payload = OllamaChatPayload {
                model: &req.model,
                messages: &req.messages,
                stream: false,
                format: req.json_mode.then_some("json"),
                options,
            };
            let resp = self.http.post(&url).json(&payload).send().await?;
            let status = resp.status();
            if !status.is_success() {
                let body = resp.text().await.unwrap_or_default();
                return Err(LlmError::RemoteStatus {
                    provider: "ollama".to_string(),
                    status: status.as_u16(),
                    body,
                });
            }
            let reply: OllamaChatReply =
                resp.json().await.map_err(|e| LlmError::InvalidResponse {
                    provider: "ollama".to_string(),
                    reason: e.to_string(),
                })?;
            let total = reply.prompt_eval_count.saturating_add(reply.eval_count);
            Ok(ChatResponse {
                content: reply.message.content,
                model: reply.model,
                usage: TokenUsage {
                    prompt_tokens: reply.prompt_eval_count,
                    completion_tokens: reply.eval_count,
                    total_tokens: total,
                },
            })
        })
    }
}
