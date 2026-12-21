//! Ordered fallback router trying multiple [`LlmProvider`] backends sequentially.

use std::sync::Arc;

use crate::types::{ChatRequest, ChatResponse, LlmError, LlmFuture, LlmProvider};

/// Sequentially tries registered [`LlmProvider`] instances until one succeeds.
#[derive(Clone)]
pub struct FallbackLlmRouter {
    providers: Vec<Arc<dyn LlmProvider>>,
}

impl FallbackLlmRouter {
    /// Construct a fallback router from a non-empty ordered list of providers.
    pub fn try_new(providers: Vec<Arc<dyn LlmProvider>>) -> Result<Self, LlmError> {
        if providers.is_empty() {
            return Err(LlmError::InvalidConfig(
                "FallbackLlmRouter requires at least one provider".to_string(),
            ));
        }
        Ok(Self { providers })
    }
}

impl LlmProvider for FallbackLlmRouter {
    fn provider_name(&self) -> &str {
        "fallback"
    }

    fn chat<'a>(&'a self, req: &'a ChatRequest) -> LlmFuture<'a, Result<ChatResponse, LlmError>> {
        Box::pin(async move {
            let mut last_err = LlmError::InvalidConfig("no providers configured".to_string());
            for provider in &self.providers {
                match provider.chat(req).await {
                    Ok(resp) => return Ok(resp),
                    Err(err) => last_err = err,
                }
            }
            Err(last_err)
        })
    }
}
