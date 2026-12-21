#![forbid(unsafe_code)]
//! Unified async chat client for Ollama and OpenAI-compatible LLM endpoints
//! with normalized token usage reporting and ordered fallback routing.

pub mod fallback;
pub mod ollama;
pub mod openai;
pub mod types;

pub use fallback::FallbackLlmRouter;
pub use ollama::{OllamaClient, OllamaConfig};
pub use openai::{OpenAiApiKey, OpenAiClient, OpenAiConfig};
pub use types::{
    ChatMessage, ChatRequest, ChatResponse, ChatRole, LlmError, LlmFuture, LlmProvider, TokenUsage,
};
