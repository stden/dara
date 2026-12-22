#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{hint::black_box, sync::Arc};

use criterion::{criterion_group, criterion_main, Criterion};
use dara_llm::{
    ChatMessage, ChatRequest, ChatResponse, FallbackLlmRouter, LlmError, LlmFuture, LlmProvider,
    TokenUsage,
};

struct FailingProvider;

impl LlmProvider for FailingProvider {
    fn provider_name(&self) -> &str {
        "primary-down"
    }

    fn chat<'a>(&'a self, _req: &'a ChatRequest) -> LlmFuture<'a, Result<ChatResponse, LlmError>> {
        Box::pin(async move {
            Err(LlmError::RemoteStatus {
                provider: "primary".to_string(),
                status: 503,
                body: "overloaded".to_string(),
            })
        })
    }
}

struct StaticProvider;

impl LlmProvider for StaticProvider {
    fn provider_name(&self) -> &str {
        "secondary-ok"
    }

    fn chat<'a>(&'a self, req: &'a ChatRequest) -> LlmFuture<'a, Result<ChatResponse, LlmError>> {
        Box::pin(async move {
            Ok(ChatResponse {
                content: "ok".to_string(),
                model: req.model.clone(),
                usage: TokenUsage {
                    prompt_tokens: 32,
                    completion_tokens: 4,
                    total_tokens: 36,
                },
            })
        })
    }
}

fn bench_llm(c: &mut Criterion) {
    let messages = vec![
        ChatMessage::system("You are a concise technical assistant."),
        ChatMessage::user("Summarize the OAuth 2.1 PKCE verification sequence."),
        ChatMessage::assistant("PKCE binds authorization codes to a SHA-256 code verifier."),
        ChatMessage::user("Now list the required HTTP status codes."),
    ];
    let req = ChatRequest::new("gpt-4o-mini", messages.clone())
        .with_temperature(0.2)
        .with_max_tokens(512)
        .with_json_mode(true);

    let messages_json = serde_json::to_string(&messages).unwrap();
    let resp = ChatResponse {
        content: "200 OK, 400 Bad Request, 401 Unauthorized, 429 Too Many Requests.".to_string(),
        model: "gpt-4o-mini".to_string(),
        usage: TokenUsage {
            prompt_tokens: 128,
            completion_tokens: 32,
            total_tokens: 160,
        },
    };
    let resp_json = serde_json::to_string(&resp).unwrap();

    c.bench_function("llm_messages_serialize", |b| {
        b.iter(|| serde_json::to_string(black_box(&messages)).unwrap())
    });

    c.bench_function("llm_messages_deserialize", |b| {
        b.iter(|| serde_json::from_str::<Vec<ChatMessage>>(black_box(&messages_json)).unwrap())
    });

    c.bench_function("llm_chat_response_deserialize", |b| {
        b.iter(|| serde_json::from_str::<ChatResponse>(black_box(&resp_json)).unwrap())
    });

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let router =
        FallbackLlmRouter::try_new(vec![Arc::new(FailingProvider), Arc::new(StaticProvider)])
            .unwrap();

    c.bench_function("llm_fallback_router_failover", |b| {
        b.iter(|| rt.block_on(router.chat(black_box(&req))).unwrap())
    });
}

criterion_group!(benches, bench_llm);
criterion_main!(benches);
