//! Core LLM chat message types, usage accounting, errors, and provider trait.

use std::{future::Future, pin::Pin};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use url::Url;

/// Boxed future alias returned by [`LlmProvider::chat`].
pub type LlmFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Role of a single message in a chat conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatRole {
    System,
    User,
    Assistant,
}

/// Single chat turn sent to an [`LlmProvider`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: ChatRole,
    pub content: String,
}

impl ChatMessage {
    /// Construct a `system` instruction message.
    #[must_use]
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: ChatRole::System,
            content: content.into(),
        }
    }

    /// Construct a `user` prompt message.
    #[must_use]
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: ChatRole::User,
            content: content.into(),
        }
    }

    /// Construct an `assistant` reply message.
    #[must_use]
    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: ChatRole::Assistant,
            content: content.into(),
        }
    }
}

/// Normalized chat completion request accepted by every [`LlmProvider`].
#[derive(Debug, Clone, PartialEq)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    pub temperature: Option<f32>,
    pub max_tokens: Option<u32>,
    pub json_mode: bool,
}

impl ChatRequest {
    /// Create a chat request targeting `model` with `messages`.
    #[must_use]
    pub fn new(model: impl Into<String>, messages: Vec<ChatMessage>) -> Self {
        Self {
            model: model.into(),
            messages,
            temperature: None,
            max_tokens: None,
            json_mode: false,
        }
    }

    /// Override sampling temperature.
    #[must_use]
    pub const fn with_temperature(mut self, temperature: f32) -> Self {
        self.temperature = Some(temperature);
        self
    }

    /// Cap generated completion tokens.
    #[must_use]
    pub const fn with_max_tokens(mut self, max_tokens: u32) -> Self {
        self.max_tokens = Some(max_tokens);
        self
    }

    /// Request strict JSON object output from the model.
    #[must_use]
    pub const fn with_json_mode(mut self, enabled: bool) -> Self {
        self.json_mode = enabled;
        self
    }
}

/// Token consumption reported by an LLM backend.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenUsage {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
}

/// Normalized chat completion response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatResponse {
    pub content: String,
    pub model: String,
    pub usage: TokenUsage,
}

/// Errors produced by LLM clients and routers.
#[derive(Debug, Error)]
pub enum LlmError {
    /// Invalid endpoint URL, API key, or router configuration.
    #[error("invalid LLM configuration: {0}")]
    InvalidConfig(String),
    /// Network or HTTP transport failure.
    #[error("LLM HTTP transport failed: {0}")]
    Http(#[from] reqwest::Error),
    /// Upstream returned a non-2xx HTTP status.
    #[error("provider '{provider}' returned HTTP {status}: {body}")]
    RemoteStatus {
        provider: String,
        status: u16,
        body: String,
    },
    /// Upstream response body was missing expected fields or invalid JSON.
    #[error("invalid LLM response from '{provider}': {reason}")]
    InvalidResponse { provider: String, reason: String },
}

/// Unified asynchronous chat completion contract.
pub trait LlmProvider: Send + Sync {
    /// Human-readable provider identifier (e.g., `"ollama"`, `"openai"`).
    fn provider_name(&self) -> &str;

    /// Send a normalized [`ChatRequest`] and return [`ChatResponse`].
    fn chat<'a>(&'a self, req: &'a ChatRequest) -> LlmFuture<'a, Result<ChatResponse, LlmError>>;
}

pub(crate) fn parse_http_base(raw: &str, label: &str) -> Result<Url, LlmError> {
    let parsed = Url::parse(raw.trim())
        .map_err(|e| LlmError::InvalidConfig(format!("invalid {label} URL: {e}")))?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err(LlmError::InvalidConfig(format!(
            "{label} URL scheme must be http or https"
        )));
    }
    Ok(parsed)
}
