#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{sync::Arc, time::Duration};

use dara_llm::{
    ChatMessage, ChatRequest, FallbackLlmRouter, LlmError, LlmProvider, OllamaClient, OllamaConfig,
    OpenAiApiKey, OpenAiClient, OpenAiConfig,
};
use serde_json::json;
use wiremock::{
    matchers::{header, method, path},
    Mock, MockServer, ResponseTemplate,
};

#[test]
fn config_and_request_builders_validate_inputs() {
    assert!(OllamaConfig::try_new("not-a-url").is_err());
    assert!(OllamaConfig::try_new("ftp://localhost:11434").is_err());
    let ollama_cfg = OllamaConfig::try_new("http://127.0.0.1:11434")
        .unwrap()
        .with_timeout(Duration::from_secs(15));
    assert_eq!(ollama_cfg.timeout, Duration::from_secs(15));

    assert!(OpenAiApiKey::try_new("   ").is_err());
    assert!(OpenAiApiKey::try_new("bad key").is_err());
    let key = OpenAiApiKey::try_new("acme-llm-token").unwrap();
    assert_eq!(format!("{key:?}"), "OpenAiApiKey([REDACTED])");
    let oa_cfg = OpenAiConfig::try_new(key)
        .unwrap()
        .with_timeout(Duration::from_secs(20));
    assert_eq!(oa_cfg.timeout, Duration::from_secs(20));
    assert!(oa_cfg.clone().with_base_url("ftp://example.test").is_err());

    assert!(FallbackLlmRouter::try_new(vec![]).is_err());

    let req = ChatRequest::new(
        "qwen3:8b",
        vec![
            ChatMessage::system("Be concise."),
            ChatMessage::user("Hello"),
            ChatMessage::assistant("Hi"),
        ],
    )
    .with_temperature(0.2)
    .with_max_tokens(128)
    .with_json_mode(true);
    assert_eq!(req.messages.len(), 3);
    assert_eq!(req.temperature, Some(0.2));
    assert_eq!(req.max_tokens, Some(128));
    assert!(req.json_mode);
}

#[tokio::test]
async fn ollama_client_chats_lists_models_and_surfaces_errors() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/api/tags"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "models": [{ "name": "qwen3:8b" }, { "name": "bge-m3" }]
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "model": "qwen3:8b",
            "message": { "role": "assistant", "content": "{\"ok\":true}" },
            "prompt_eval_count": 12,
            "eval_count": 8
        })))
        .mount(&server)
        .await;

    let client = OllamaClient::try_new(OllamaConfig::try_new(&server.uri()).unwrap()).unwrap();
    assert_eq!(client.provider_name(), "ollama");
    assert_eq!(
        client.list_models().await.unwrap(),
        vec!["qwen3:8b".to_string(), "bge-m3".to_string()]
    );

    let req = ChatRequest::new("qwen3:8b", vec![ChatMessage::user("ping")])
        .with_temperature(0.1)
        .with_max_tokens(64)
        .with_json_mode(true);
    let reply = client.chat(&req).await.unwrap();
    assert_eq!(reply.content, "{\"ok\":true}");
    assert_eq!(reply.usage.total_tokens, 20);

    // Status error + invalid JSON responses
    let err_server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/tags"))
        .respond_with(ResponseTemplate::new(503).set_body_string("busy"))
        .mount(&err_server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(ResponseTemplate::new(500).set_body_string("boom"))
        .mount(&err_server)
        .await;
    let err_client =
        OllamaClient::try_new(OllamaConfig::try_new(&err_server.uri()).unwrap()).unwrap();
    assert!(matches!(
        err_client.list_models().await,
        Err(LlmError::RemoteStatus { status: 503, .. })
    ));
    assert!(matches!(
        err_client.chat(&req).await,
        Err(LlmError::RemoteStatus { status: 500, .. })
    ));

    let bad_json_server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/tags"))
        .respond_with(ResponseTemplate::new(200).set_body_string("not-json"))
        .mount(&bad_json_server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(ResponseTemplate::new(200).set_body_string("not-json"))
        .mount(&bad_json_server)
        .await;
    let bad_client =
        OllamaClient::try_new(OllamaConfig::try_new(&bad_json_server.uri()).unwrap()).unwrap();
    assert!(matches!(
        bad_client.list_models().await,
        Err(LlmError::InvalidResponse { .. })
    ));
    assert!(matches!(
        bad_client.chat(&req).await,
        Err(LlmError::InvalidResponse { .. })
    ));

    let closed =
        OllamaClient::try_new(OllamaConfig::try_new("http://127.0.0.1:1").unwrap()).unwrap();
    assert!(matches!(closed.list_models().await, Err(LlmError::Http(_))));
    assert!(matches!(closed.chat(&req).await, Err(LlmError::Http(_))));
}

#[tokio::test]
async fn openai_client_and_fallback_router_work_end_to_end() {
    let failing = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(ResponseTemplate::new(503).set_body_string("down"))
        .mount(&failing)
        .await;

    let openai = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(header("authorization", "Bearer acme-openai-token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "model": "gpt-test",
            "choices": [{ "message": { "role": "assistant", "content": "ok-from-fallback" } }],
            "usage": { "prompt_tokens": 5, "completion_tokens": 4, "total_tokens": 9 }
        })))
        .mount(&openai)
        .await;

    let primary =
        Arc::new(OllamaClient::try_new(OllamaConfig::try_new(&failing.uri()).unwrap()).unwrap());
    let secondary = Arc::new(
        OpenAiClient::try_new(
            OpenAiConfig::try_new(OpenAiApiKey::try_new("acme-openai-token").unwrap())
                .unwrap()
                .with_base_url(&openai.uri())
                .unwrap(),
        )
        .unwrap(),
    );
    assert_eq!(secondary.provider_name(), "openai");

    let router = FallbackLlmRouter::try_new(vec![primary.clone(), secondary]).unwrap();
    assert_eq!(router.provider_name(), "fallback");

    let req = ChatRequest::new("gpt-test", vec![ChatMessage::user("hi")]).with_json_mode(true);
    let res = router.chat(&req).await.unwrap();
    assert_eq!(res.content, "ok-from-fallback");
    assert_eq!(res.usage.total_tokens, 9);

    // Exhausted fallback returns last error
    let all_fail = FallbackLlmRouter::try_new(vec![primary]).unwrap();
    assert!(matches!(
        all_fail.chat(&req).await,
        Err(LlmError::RemoteStatus { status: 503, .. })
    ));

    // OpenAI status error, invalid JSON, and empty choices
    let oa_err = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(429).set_body_string("quota"))
        .mount(&oa_err)
        .await;
    let oa_err_client = OpenAiClient::try_new(
        OpenAiConfig::try_new(OpenAiApiKey::try_new("acme-openai-token").unwrap())
            .unwrap()
            .with_base_url(&oa_err.uri())
            .unwrap(),
    )
    .unwrap();
    assert!(matches!(
        oa_err_client.chat(&req).await,
        Err(LlmError::RemoteStatus { status: 429, .. })
    ));

    let oa_bad = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string("bad"))
        .mount(&oa_bad)
        .await;
    let oa_bad_client = OpenAiClient::try_new(
        OpenAiConfig::try_new(OpenAiApiKey::try_new("acme-openai-token").unwrap())
            .unwrap()
            .with_base_url(&oa_bad.uri())
            .unwrap(),
    )
    .unwrap();
    assert!(matches!(
        oa_bad_client.chat(&req).await,
        Err(LlmError::InvalidResponse { .. })
    ));

    let oa_empty = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "model": "gpt-test",
            "choices": []
        })))
        .mount(&oa_empty)
        .await;
    let oa_empty_client = OpenAiClient::try_new(
        OpenAiConfig::try_new(OpenAiApiKey::try_new("acme-openai-token").unwrap())
            .unwrap()
            .with_base_url(&oa_empty.uri())
            .unwrap(),
    )
    .unwrap();
    assert!(matches!(
        oa_empty_client.chat(&req).await,
        Err(LlmError::InvalidResponse { .. })
    ));

    let oa_closed = OpenAiClient::try_new(
        OpenAiConfig::try_new(OpenAiApiKey::try_new("acme-openai-token").unwrap())
            .unwrap()
            .with_base_url("http://127.0.0.1:1")
            .unwrap(),
    )
    .unwrap();
    assert!(matches!(oa_closed.chat(&req).await, Err(LlmError::Http(_))));
}
