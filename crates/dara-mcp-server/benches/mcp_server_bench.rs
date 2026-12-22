#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{hint::black_box, sync::Arc};

use criterion::{criterion_group, criterion_main, Criterion};
use dara_mcp_server::{
    humanize_tool_name, BoxFuture, McpProtocolVersion, McpRequestContext, McpServer,
    McpServerError, McpServerInfo, McpTool, ToolAnnotations, ToolDefinition, ToolName, ToolResult,
};
use http::HeaderMap;
use serde_json::{json, Value};

struct EchoTool {
    def: ToolDefinition,
}

impl McpTool for EchoTool {
    fn definition(&self) -> &ToolDefinition {
        &self.def
    }

    fn call<'a>(
        &'a self,
        _ctx: &'a McpRequestContext,
        arguments: Value,
    ) -> BoxFuture<'a, Result<ToolResult, McpServerError>> {
        Box::pin(async move {
            let msg = arguments.get("msg").and_then(Value::as_str).unwrap_or("ok");
            Ok(ToolResult::text(msg))
        })
    }
}

fn bench_mcp_server(c: &mut Criterion) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();

    let tool = Arc::new(EchoTool {
        def: ToolDefinition {
            name: ToolName::try_new("acme_echo").unwrap(),
            title: Some("Echo".to_string()),
            description: "Echo input payload".to_string(),
            input_schema: json!({"type": "object", "properties": {"msg": {"type": "string"}}}),
            output_schema: None,
            annotations: Some(ToolAnnotations::read_only()),
        },
    });
    let info = McpServerInfo::try_new("acme-mcp", "Acme Benchmark MCP", "1.0.0").unwrap();
    let server = McpServer::builder(info).tool(tool).build().unwrap();
    let ctx = McpRequestContext::new(HeaderMap::new(), None, McpProtocolVersion::default());

    let ping_req = br#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
    let list_req = br#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#;
    let call_req =
        br#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"acme_echo","arguments":{"msg":"hello"}}}"#;

    c.bench_function("mcp_dispatch_ping", |b| {
        b.iter(|| rt.block_on(server.dispatch_rpc(black_box(&ctx), black_box(ping_req))))
    });

    c.bench_function("mcp_dispatch_tools_list", |b| {
        b.iter(|| rt.block_on(server.dispatch_rpc(black_box(&ctx), black_box(list_req))))
    });

    c.bench_function("mcp_dispatch_tools_call", |b| {
        b.iter(|| rt.block_on(server.dispatch_rpc(black_box(&ctx), black_box(call_req))))
    });

    c.bench_function("mcp_humanize_tool_name", |b| {
        b.iter(|| humanize_tool_name(black_box("admin_list_verified_reviews")))
    });
}

criterion_group!(benches, bench_mcp_server);
criterion_main!(benches);
