//! OpenAI-compatible chat completions client (`/v1/chat/completions`).
//!
//! Compatible with OpenAI, DeepSeek, OpenRouter, vLLM, and LiteLLM proxies.

use std::{fmt, time::Duration};

use serde::{Deserialize, Serialize};
use url::Url;

use crate::types::{
    parse_http_base, ChatMessage, ChatRequest, ChatResponse, LlmError, LlmFuture, LlmProvider,
    TokenUsage,
};

const DEFAULT_OPENAI_BASE: &str = "https://api.openai.com";

/// Redacted Bearer API key for OpenAI-compatible providers.
#[derive(Clone, PartialEq, Eq)]
pub struct OpenAiApiKey(String);

impl OpenAiApiKey {
    /// Validate a non-empty API key without whitespace or control characters.
    pub fn try_new(raw: &str) -> Result<Self, LlmError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(LlmError::InvalidConfig(
                "API key must be non-empty without whitespace".to_string(),
            ));
        }
        Ok(Self(trimmed.to_string()))
    }

    /// Borrow the raw API key slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for OpenAiApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OpenAiApiKey([REDACTED])")
    }
}

/// Configuration for [`OpenAiClient`].
#[derive(Debug, Clone)]
pub struct OpenAiConfig {
    pub base_url: Url,
    pub api_key: OpenAiApiKey,
    pub timeout: Duration,
}

impl OpenAiConfig {
    /// Construct an [`OpenAiConfig`] targeting `https://api.openai.com`.
    pub fn try_new(api_key: OpenAiApiKey) -> Result<Self, LlmError> {
        parse_http_base(DEFAULT_OPENAI_BASE, "OpenAI").map(|base_url| Self {
            base_url,
            api_key,
            timeout: Duration::from_secs(60),
        })
    }

    /// Override the base URL (e.g., for DeepSeek, vLLM, or local `wiremock` servers).
    pub fn with_base_url(mut self, base_url: &str) -> Result<Self, LlmError> {
        self.base_url = parse_http_base(base_url, "OpenAI")?;
        Ok(self)
    }

    /// Override request timeout.
    #[must_use]
    pub const fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
}

#[derive(Serialize)]
struct ResponseFormat {
    #[serde(rename = "type")]
    kind: &'static str,
}

#[derive(Serialize)]
struct OpenAiChatPayload<'a> {
    model: &'a str,
    messages: &'a [ChatMessage],
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    response_format: Option<ResponseFormat>,
}

#[derive(Deserialize)]
struct OpenAiChatReply {
    model: String,
    choices: Vec<OpenAiChoice>,
    #[serde(default)]
    usage: TokenUsage,
}

#[derive(Deserialize)]
struct OpenAiChoice {
    message: OpenAiReplyMessage,
}

#[derive(Deserialize)]
struct OpenAiReplyMessage {
    content: String,
}

/// Async OpenAI-compatible client implementing [`LlmProvider`].
#[derive(Clone)]
pub struct OpenAiClient {
    config: OpenAiConfig,
    http: reqwest::Client,
}

impl OpenAiClient {
    /// Build an [`OpenAiClient`] with a pooled `reqwest::Client`.
    pub fn try_new(config: OpenAiConfig) -> Result<Self, LlmError> {
        reqwest::Client::builder()
            .timeout(config.timeout)
            .build()
            .map(|http| Self { config, http })
            .map_err(LlmError::from)
    }
}

impl LlmProvider for OpenAiClient {
    fn provider_name(&self) -> &str {
        "openai"
    }

    fn chat<'a>(&'a self, req: &'a ChatRequest) -> LlmFuture<'a, Result<ChatResponse, LlmError>> {
        Box::pin(async move {
            let url = format!(
                "{}/v1/chat/completions",
                self.config.base_url.as_str().trim_end_matches('/')
            );
            let payload = OpenAiChatPayload {
                model: &req.model,
                messages: &req.messages,
                temperature: req.temperature,
                max_tokens: req.max_tokens,
                response_format: req.json_mode.then_some(ResponseFormat {
                    kind: "json_object",
                }),
            };
            let resp = self
                .http
                .post(&url)
                .bearer_auth(self.config.api_key.as_str())
                .json(&payload)
                .send()
                .await?;
            let status = resp.status();
            if !status.is_success() {
                let body = resp.text().await.unwrap_or_default();
                return Err(LlmError::RemoteStatus {
                    provider: "openai".to_string(),
                    status: status.as_u16(),
                    body,
                });
            }
            let reply: OpenAiChatReply =
                resp.json().await.map_err(|e| LlmError::InvalidResponse {
                    provider: "openai".to_string(),
                    reason: e.to_string(),
                })?;
            let Some(choice) = reply.choices.into_iter().next() else {
                return Err(LlmError::InvalidResponse {
                    provider: "openai".to_string(),
                    reason: "response contained no choices".to_string(),
                });
            };
            Ok(ChatResponse {
                content: choice.message.content,
                model: reply.model,
                usage: reply.usage,
            })
        })
    }
}
