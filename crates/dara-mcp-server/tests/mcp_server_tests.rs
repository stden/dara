#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use axum::{
    body::Body,
    http::{header, Extensions, Method, Request, StatusCode},
    middleware,
};
use dara_mcp_server::{
    mcp_public_router, mcp_router, mcp_router_at, mcp_rpc_router, BoxFuture, ContentBlock,
    DispatchOutcome, JsonRpcErrorCode, McpPrompt, McpProtocolVersion, McpRequestContext,
    McpResource, McpServer, McpServerError, McpServerInfo, McpTool, PromptArgument,
    PromptDefinition, PromptMessage, PromptName, PromptResponse, PromptRole, ResourceContent,
    ResourceDefinition, ResourceUri, ToolAnnotations, ToolDefinition, ToolName, ToolResult,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

struct QuoteTool {
    def: ToolDefinition,
}

impl McpTool for QuoteTool {
    fn definition(&self) -> &ToolDefinition {
        &self.def
    }

    fn call<'a>(
        &'a self,
        _ctx: &'a McpRequestContext,
        arguments: Value,
    ) -> BoxFuture<'a, Result<ToolResult, McpServerError>> {
        Box::pin(async move {
            let qty = arguments.get("qty").and_then(Value::as_i64).unwrap_or(0);
            if qty <= 0 {
                return Err(McpServerError::ToolExecution(
                    "qty must be positive".to_string(),
                ));
            }
            Ok(ToolResult::json(
                json!({ "qty": qty, "total_cents": qty * 500 }),
            ))
        })
    }
}

struct GuideResource {
    def: ResourceDefinition,
    fail: bool,
}

impl McpResource for GuideResource {
    fn definition(&self) -> &ResourceDefinition {
        &self.def
    }

    fn read<'a>(
        &'a self,
        _ctx: &'a McpRequestContext,
    ) -> BoxFuture<'a, Result<ResourceContent, McpServerError>> {
        Box::pin(async move {
            if self.fail {
                return Err(McpServerError::ResourceNotFound(
                    "resource unavailable".to_string(),
                ));
            }
            Ok(ResourceContent {
                uri: self.def.uri.clone(),
                mime_type: "text/markdown".to_string(),
                text: "# Acme Guide\n\nSynthetic documentation.".to_string(),
            })
        })
    }
}

struct SupportPrompt {
    def: PromptDefinition,
    fail: bool,
}

impl McpPrompt for SupportPrompt {
    fn definition(&self) -> &PromptDefinition {
        &self.def
    }

    fn render<'a>(
        &'a self,
        _ctx: &'a McpRequestContext,
        arguments: Value,
    ) -> BoxFuture<'a, Result<PromptResponse, McpServerError>> {
        Box::pin(async move {
            if self.fail {
                return Err(McpServerError::PromptNotFound(
                    "prompt disabled".to_string(),
                ));
            }
            let topic = arguments
                .get("topic")
                .and_then(Value::as_str)
                .unwrap_or("general");
            Ok(PromptResponse {
                description: "Acme customer guide".to_string(),
                messages: vec![PromptMessage {
                    role: PromptRole::User,
                    content: ContentBlock::Text {
                        text: format!("Summarize {topic} for Alice."),
                    },
                }],
            })
        })
    }
}

fn quote_tool(name: &str) -> Arc<QuoteTool> {
    Arc::new(QuoteTool {
        def: ToolDefinition {
            name: ToolName::try_new(name).unwrap(),
            title: Some("Calculate Quote".to_string()),
            description: "Compute synthetic unit total".to_string(),
            input_schema: json!({ "type": "object" }),
            output_schema: None,
            annotations: Some(ToolAnnotations::read_only()),
        },
    })
}

fn guide_resource(uri: &str, fail: bool) -> Arc<GuideResource> {
    Arc::new(GuideResource {
        def: ResourceDefinition {
            uri: ResourceUri::try_new(uri).unwrap(),
            name: "guide".to_string(),
            description: Some("Guide resource".to_string()),
            mime_type: "text/markdown".to_string(),
        },
        fail,
    })
}

fn support_prompt(name: &str, fail: bool) -> Arc<SupportPrompt> {
    Arc::new(SupportPrompt {
        def: PromptDefinition {
            name: PromptName::try_new(name).unwrap(),
            description: "Help prompt".to_string(),
            arguments: vec![PromptArgument {
                name: "topic".to_string(),
                description: "Topic slug".to_string(),
                required: false,
            }],
        },
        fail,
    })
}

async fn read_json(resp: axum::response::Response) -> Value {
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

#[test]
fn protocol_types_newtypes_and_builder_validation_work() {
    assert_eq!(McpProtocolVersion::default().as_str(), "2025-06-18");
    assert_eq!(
        McpProtocolVersion::negotiate(Some("2025-03-26")).to_string(),
        "2025-03-26"
    );
    assert_eq!(
        McpProtocolVersion::negotiate(Some("2024-11-05")),
        McpProtocolVersion::V2024_11_05
    );
    assert_eq!(
        McpProtocolVersion::negotiate(Some("2025-06-18")),
        McpProtocolVersion::V2025_06_18
    );
    assert_eq!(
        McpProtocolVersion::negotiate(Some("unknown")),
        McpProtocolVersion::V2025_06_18
    );
    assert_eq!(McpProtocolVersion::all().len(), 3);

    assert_eq!(JsonRpcErrorCode::ParseError.code(), -32700);
    assert_eq!(JsonRpcErrorCode::InvalidRequest.code(), -32600);
    assert_eq!(JsonRpcErrorCode::MethodNotFound.code(), -32601);
    assert_eq!(JsonRpcErrorCode::InvalidParams.code(), -32602);
    assert_eq!(JsonRpcErrorCode::InternalError.code(), -32603);

    assert!(ToolName::try_new("").is_err());
    assert!(ToolName::try_new("bad name").is_err());
    assert!(ResourceUri::try_new("acme://bad\nuri").is_err());
    let tn = ToolName::try_new("quote").unwrap();
    assert_eq!(tn.as_ref(), "quote");
    assert_eq!(tn.to_string(), "quote");

    let ru = ResourceUri::try_new("acme://guide").unwrap();
    assert_eq!(ru.as_ref(), "acme://guide");
    assert_eq!(ru.to_string(), "acme://guide");

    let pn = PromptName::try_new("assist").unwrap();
    assert_eq!(pn.as_ref(), "assist");
    assert_eq!(pn.to_string(), "assist");

    let _ann = ToolAnnotations::mutating();
    let _txt = ToolResult::text("hello");
    assert!(McpServerInfo::try_new("", "Title", "1.0").is_err());
    let info = McpServerInfo::try_new("acme-mcp", "Acme MCP", "0.1.0")
        .unwrap()
        .with_instructions("   ")
        .with_instructions("Use read-only tools first.")
        .with_public_endpoint("  ")
        .with_public_endpoint("https://api.example.test/mcp")
        .with_oauth_protected_resource("  ")
        .with_oauth_protected_resource(
            "https://api.example.test/.well-known/oauth-protected-resource",
        );

    let info_clone = info.clone();
    assert!(McpServer::builder(info.clone())
        .max_batch_size(0)
        .build()
        .is_err());
    assert!(McpServer::builder(info.clone())
        .tool(quote_tool("dup"))
        .tool(quote_tool("dup"))
        .build()
        .is_err());
    assert!(McpServer::builder(info.clone())
        .resource(guide_resource("acme://dup", false))
        .resource(guide_resource("acme://dup", false))
        .build()
        .is_err());
    assert!(McpServer::builder(info_clone)
        .prompt(support_prompt("dup", false))
        .prompt(support_prompt("dup", false))
        .build()
        .is_err());

    let err = McpServerError::InvalidParams("bad arg".to_string());
    assert!(!err.to_string().is_empty() && !format!("{err:?}").is_empty());
}

#[tokio::test]
async fn streamable_http_mcp_lifecycle_batch_resources_prompts_and_errors() {
    struct NoopLog;
    impl tracing::log::Log for NoopLog {
        fn enabled(&self, _metadata: &tracing::log::Metadata<'_>) -> bool {
            true
        }
        fn log(&self, record: &tracing::log::Record<'_>) {
            let _ = record.args().to_string();
        }
        fn flush(&self) {}
    }
    static NOOP_LOG: NoopLog = NoopLog;
    let _ = tracing::log::set_logger(&NOOP_LOG);
    tracing::log::set_max_level(tracing::log::LevelFilter::Trace);

    let info = McpServerInfo::try_new("acme-mcp", "Acme MCP", "0.1.0")
        .unwrap()
        .with_instructions("Follow Acme guidelines.")
        .with_public_endpoint("https://api.example.test/mcp")
        .with_oauth_protected_resource(
            "https://api.example.test/.well-known/oauth-protected-resource",
        );

    let server = Arc::new(
        McpServer::builder(info)
            .tool(quote_tool("calculate_quote"))
            .resource(guide_resource("acme://guide", false))
            .resource(guide_resource("acme://broken", true))
            .prompt(support_prompt("support_brief", false))
            .prompt(support_prompt("broken_prompt", true))
            .max_batch_size(4)
            .build()
            .unwrap(),
    );
    assert_eq!(server.info().name, "acme-mcp");
    let app = mcp_router(server.clone());

    // 1. Discovery + Status endpoints
    let disc = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/.well-known/mcp.json")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(disc.status(), StatusCode::OK);
    let disc_json = read_json(disc).await;
    assert_eq!(disc_json["endpoint"], "https://api.example.test/mcp");
    assert_eq!(disc_json["authentication"]["type"], "oauth2");

    let status = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/mcp/status")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(status.status(), StatusCode::OK);
    assert_eq!(read_json(status).await["status"], "ok");

    // 2. OPTIONS, DELETE, GET JSON vs GET SSE, unsupported HTTP method
    for method in [Method::OPTIONS, Method::DELETE] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri("/mcp")
                    .header("mcp-session-id", "sess-fixed")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            res.headers()
                .get("mcp-session-id")
                .and_then(|v| v.to_str().ok()),
            Some("sess-fixed")
        );
    }

    let get_json = app
        .clone()
        .oneshot(Request::builder().uri("/mcp").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(get_json.status(), StatusCode::OK);

    let get_sse = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/mcp")
                .header(header::ACCEPT, "text/event-stream")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(get_sse.status(), StatusCode::METHOD_NOT_ALLOWED);

    let put_unsupported = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri("/mcp")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(put_unsupported.status(), StatusCode::METHOD_NOT_ALLOWED);

    // 3. Initialize allocates session ID and negotiates protocol version
    let init_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/mcp")
                .body(Body::from(
                    json!({
                        "jsonrpc": "2.0",
                        "id": 1,
                        "method": "initialize",
                        "params": { "protocolVersion": "2025-03-26" }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(init_res.status(), StatusCode::OK);
    assert_eq!(
        init_res
            .headers()
            .get("mcp-protocol-version")
            .and_then(|v| v.to_str().ok()),
        Some("2025-03-26")
    );
    assert!(init_res.headers().get("mcp-session-id").is_some());
    let init_json = read_json(init_res).await;
    assert_eq!(init_json["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(
        init_json["result"]["instructions"],
        "Follow Acme guidelines."
    );

    // 4. Ping, tools/list, tools/call (success, execution err, unknown tool, missing name)
    for (req, expect_path, expect_val) in [
        (
            json!({ "jsonrpc": "2.0", "id": 2, "method": "ping" }),
            "/result",
            json!({}),
        ),
        (
            json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "calculate_quote", "arguments": { "qty": 3 } } }),
            "/result/structuredContent/total_cents",
            json!(1500),
        ),
        (
            json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": { "name": "calculate_quote", "arguments": { "qty": 0 } } }),
            "/result/isError",
            json!(true),
        ),
        (
            json!({ "jsonrpc": "2.0", "id": 40, "method": "tools/call", "params": { "name": "calculate_quote" } }),
            "/result/isError",
            json!(true),
        ),
        (
            json!({ "jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": { "name": "nonexistent" } }),
            "/result/isError",
            json!(true),
        ),
        (
            json!({ "jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": {} }),
            "/error/code",
            json!(-32602),
        ),
    ] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/mcp")
                    .body(Body::from(req.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let body = read_json(res).await;
        assert_eq!(body.pointer(expect_path), Some(&expect_val), "body: {body}");
    }

    // 5. List & read resources, list & get prompts, and unknown method
    for (req, ok_ptr) in [
        (
            json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/list" }),
            "/result/tools",
        ),
        (
            json!({ "jsonrpc": "2.0", "id": 8, "method": "resources/list" }),
            "/result/resources",
        ),
        (
            json!({ "jsonrpc": "2.0", "id": 9, "method": "resources/read", "params": { "uri": "acme://guide" } }),
            "/result/contents",
        ),
        (
            json!({ "jsonrpc": "2.0", "id": 10, "method": "prompts/list" }),
            "/result/prompts",
        ),
        (
            json!({ "jsonrpc": "2.0", "id": 11, "method": "prompts/get", "params": { "name": "support_brief", "arguments": { "topic": "billing" } } }),
            "/result/messages",
        ),
    ] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/mcp")
                    .body(Body::from(req.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let body = read_json(res).await;
        assert!(body.pointer(ok_ptr).is_some(), "body: {body}");
    }

    // Resource/prompt error branches + unknown RPC method
    for req in [
        json!({ "jsonrpc": "2.0", "id": 12, "method": "resources/read", "params": {} }),
        json!({ "jsonrpc": "2.0", "id": 13, "method": "resources/read", "params": { "uri": "acme://missing" } }),
        json!({ "jsonrpc": "2.0", "id": 14, "method": "resources/read", "params": { "uri": "acme://broken" } }),
        json!({ "jsonrpc": "2.0", "id": 15, "method": "prompts/get", "params": {} }),
        json!({ "jsonrpc": "2.0", "id": 16, "method": "prompts/get", "params": { "name": "missing" } }),
        json!({ "jsonrpc": "2.0", "id": 17, "method": "prompts/get", "params": { "name": "broken_prompt" } }),
        json!({ "jsonrpc": "2.0", "id": 18, "method": "custom/unknown" }),
    ] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/mcp")
                    .body(Body::from(req.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let body = read_json(res).await;
        assert!(body.get("error").is_some(), "body: {body}");
    }

    // 6. Malformed JSON, non-object request, invalid JSON-RPC version, notification -> 202
    let parse_err = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/mcp")
                .body(Body::from("{invalid"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(read_json(parse_err).await["error"]["code"], -32700);

    let invalid_ver = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/mcp")
                .body(Body::from(
                    json!({ "jsonrpc": "1.0", "id": 9, "method": "ping" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(read_json(invalid_ver).await["error"]["code"], -32600);

    let non_obj = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/mcp")
                .body(Body::from("42"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(read_json(non_obj).await["error"]["code"], -32600);

    let notif = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/mcp")
                .body(Body::from(
                    json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(notif.status(), StatusCode::ACCEPTED);

    // 7. Batch handling: empty batch, oversized batch, mixed batch, all-notification batch
    for bad_batch in [json!([]), json!([1, 2, 3, 4, 5])] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/mcp")
                    .body(Body::from(bad_batch.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(read_json(res).await["error"]["code"], -32600);
    }

    let mixed_batch = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/mcp")
                .body(Body::from(
                    json!([
                        { "jsonrpc": "2.0", "method": "notifications/ping" },
                        { "jsonrpc": "2.0", "id": 99, "method": "ping" }
                    ])
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let batch_json = read_json(mixed_batch).await;
    assert_eq!(batch_json.as_array().unwrap().len(), 1);
    assert_eq!(batch_json[0]["id"], 99);

    struct VisitAll;
    impl tracing::field::Visit for VisitAll {
        fn record_debug(&mut self, _field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            let _ = format!("{value:?}");
        }
    }
    struct TraceAll;
    impl tracing::Subscriber for TraceAll {
        fn register_callsite(
            &self,
            _metadata: &'static tracing::Metadata<'static>,
        ) -> tracing::subscriber::Interest {
            tracing::subscriber::Interest::sometimes()
        }
        fn max_level_hint(&self) -> Option<tracing::level_filters::LevelFilter> {
            Some(tracing::level_filters::LevelFilter::TRACE)
        }
        fn enabled(&self, _metadata: &tracing::Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _span: &tracing::span::Id, values: &tracing::span::Record<'_>) {
            values.record(&mut VisitAll);
        }
        fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            event.record(&mut VisitAll);
        }
        fn enter(&self, _span: &tracing::span::Id) {}
        fn exit(&self, _span: &tracing::span::Id) {}
    }
    let _ = tracing::subscriber::set_global_default(TraceAll);

    let notif_batch = app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/mcp")
                .body(Body::from(
                    json!([{ "jsonrpc": "2.0", "method": "notifications/initialized" }])
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(notif_batch.status(), StatusCode::ACCEPTED);

    // 8. Custom mount path (`/api/mcp` and empty `/`), minimal McpServerInfo without instructions/endpoints
    let minimal_server = Arc::new(
        McpServer::builder(McpServerInfo::try_new("min", "Min", "0.1.0").unwrap())
            .build()
            .unwrap(),
    );
    let ctx = McpRequestContext::new(Default::default(), None, McpProtocolVersion::V2025_06_18);
    let outcome = minimal_server
        .dispatch_rpc(&ctx, br#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#)
        .await;
    assert!(matches!(outcome, DispatchOutcome::Json { .. }));
    let ctx_with_sess = McpRequestContext::new(
        Default::default(),
        Some("existing-sess".to_string()),
        McpProtocolVersion::V2025_06_18,
    );
    let _outcome2 = minimal_server
        .dispatch_rpc(
            &ctx_with_sess,
            br#"{"jsonrpc":"2.0","id":2,"method":"initialize"}"#,
        )
        .await;
    assert!(minimal_server
        .discovery_document()
        .get("endpoint")
        .is_none());
    assert_eq!(
        minimal_server.discovery_document()["mcpVersion"],
        "2025-06-18"
    );
    let _root_fallback = mcp_router_at(minimal_server.clone(), "/");

    let custom_app = mcp_router_at(minimal_server, "/api/mcp/");
    let custom_status = custom_app
        .oneshot(
            Request::builder()
                .uri("/api/mcp/status")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(custom_status.status(), StatusCode::OK);

    // 9. Request extensions propagation, ToolPolicyFn enforcement, and split public/rpc routers
    #[derive(Clone)]
    struct CallerSubject(&'static str);

    struct EchoSubjectTool {
        def: ToolDefinition,
    }
    impl McpTool for EchoSubjectTool {
        fn definition(&self) -> &ToolDefinition {
            &self.def
        }
        fn call<'a>(
            &'a self,
            ctx: &'a McpRequestContext,
            _arguments: Value,
        ) -> BoxFuture<'a, Result<ToolResult, McpServerError>> {
            Box::pin(async move {
                let subj = ctx
                    .extension::<CallerSubject>()
                    .map_or("anonymous", |s| s.0);
                Ok(ToolResult::json(json!({ "subject": subj })))
            })
        }
    }

    let policy_server = Arc::new(
        McpServer::builder(
            McpServerInfo::try_new("policy-mcp", "Policy MCP", "0.1.0")
                .unwrap()
                .with_public_endpoint("https://api.example.test/mcp"),
        )
        .tool(Arc::new(EchoSubjectTool {
            def: ToolDefinition {
                name: ToolName::try_new("write_item").unwrap(),
                title: None,
                description: "Write item".to_string(),
                input_schema: json!({ "type": "object" }),
                output_schema: None,
                annotations: Some(ToolAnnotations::mutating()),
            },
        }))
        .with_tool_policy(|ctx, def| {
            let needs_auth = def.annotations.is_some_and(|a| !a.read_only_hint);
            if needs_auth && ctx.extension::<CallerSubject>().is_none() {
                return Err("CallerSubject extension missing".to_string());
            }
            Ok(())
        })
        .build()
        .unwrap(),
    );

    assert!(ctx.extension::<CallerSubject>().is_none());
    let mut exts = Extensions::new();
    exts.insert(CallerSubject("alice"));
    let ctx_ext = ctx.with_extensions(exts);
    assert_eq!(
        ctx_ext.extension::<CallerSubject>().map(|s| s.0),
        Some("alice")
    );

    let split_public = mcp_public_router(policy_server.clone());
    let public_res = split_public
        .oneshot(
            Request::builder()
                .uri("/.well-known/mcp.json")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(public_res.status(), StatusCode::OK);
    let public_doc = read_json(public_res).await;
    assert_eq!(public_doc["mcpVersion"], "2025-06-18");
    assert_eq!(public_doc["endpoint"], "https://api.example.test/mcp");

    let denied_rpc = mcp_rpc_router(policy_server.clone())
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/mcp")
                .body(Body::from(
                    json!({
                        "jsonrpc": "2.0",
                        "id": 1,
                        "method": "tools/call",
                        "params": { "name": "write_item", "arguments": {} }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let denied_body = read_json(denied_rpc).await;
    assert_eq!(denied_body["result"]["isError"], true);

    let allowed_rpc = mcp_rpc_router(policy_server)
        .layer(middleware::from_fn(
            |mut req: axum::extract::Request, next: middleware::Next| async move {
                req.extensions_mut().insert(CallerSubject("bob"));
                next.run(req).await
            },
        ))
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/mcp")
                .body(Body::from(
                    json!({
                        "jsonrpc": "2.0",
                        "id": 2,
                        "method": "tools/call",
                        "params": { "name": "write_item", "arguments": {} }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let allowed_body = read_json(allowed_rpc).await;
    assert_eq!(allowed_body["result"]["isError"], false);
    assert!(allowed_body["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("bob"));
}

#[test]
fn tool_annotations_humanize_title_and_object_only_structured_content() {
    use dara_mcp_server::humanize_tool_name;

    assert_eq!(humanize_tool_name("list_site_ideas"), "List site ideas");
    assert_eq!(humanize_tool_name("search"), "Search");
    assert_eq!(humanize_tool_name(""), "");

    let ro = ToolAnnotations::read_only();
    assert!(ro.read_only_hint);
    assert!(!ro.destructive_hint);
    assert!(ro.idempotent_hint);
    assert!(!ro.open_world_hint);

    let dest = ToolAnnotations::destructive().with_open_world(true);
    assert!(!dest.read_only_hint);
    assert!(dest.destructive_hint);
    assert!(!dest.idempotent_hint);
    assert!(dest.open_world_hint);

    let def = ToolDefinition {
        name: ToolName::try_new("delete_draft").unwrap(),
        title: None,
        description: "Delete draft".to_string(),
        input_schema: json!({ "type": "object" }),
        output_schema: None,
        annotations: Some(dest),
    }
    .with_default_title();
    assert_eq!(def.title.as_deref(), Some("Delete draft"));
    assert_eq!(
        def.clone().with_default_title().title.as_deref(),
        Some("Delete draft")
    );

    let obj_res = ToolResult::json(json!({ "ok": true }));
    assert_eq!(obj_res.structured_content, Some(json!({ "ok": true })));

    let arr_res = ToolResult::json(json!(["a", "b"]));
    assert!(arr_res.structured_content.is_none());
    assert!(
        arr_res.content[0]
            == dara_mcp_server::ContentBlock::Text {
                text: "[\n  \"a\",\n  \"b\"\n]".to_string()
            }
    );
}
