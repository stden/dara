# dara-mcp-server

Stateless Streamable HTTP Model Context Protocol (MCP) JSON-RPC 2.0 server toolkit for Axum.

Provides:

- Trait-based registries for tools (`McpTool`), resources (`McpResource`), and prompts (`McpPrompt`).
- JSON-RPC 2.0 single and batch dispatch (`initialize`, `ping`, `tools/list`, `tools/call`, `resources/list`, `resources/read`, `prompts/list`, `prompts/get`).
- Protocol version negotiation (`2025-06-18`, `2025-03-26`, `2024-11-05`) and automatic `Mcp-Session-Id` assignment.
- Out-of-the-box Axum routes for `/mcp`, `/mcp/status`, and `/.well-known/mcp.json`, composable with `dara-mcp-oauth` middleware.

## Quick Example

```rust,no_run
use std::sync::Arc;
use dara_mcp_server::{
    mcp_router, BoxFuture, McpRequestContext, McpServer, McpServerError, McpServerInfo, McpTool,
    ToolAnnotations, ToolDefinition, ToolName, ToolResult,
};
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
        Box::pin(async move { Ok(ToolResult::json(arguments)) })
    }
}

let info = McpServerInfo::try_new("acme-mcp", "Acme MCP Server", "0.1.0").unwrap();
let echo = Arc::new(EchoTool {
    def: ToolDefinition {
        name: ToolName::try_new("echo").unwrap(),
        title: Some("Echo input".to_string()),
        description: "Returns the provided JSON arguments.".to_string(),
        input_schema: json!({ "type": "object" }),
        output_schema: None,
        annotations: Some(ToolAnnotations::read_only()),
    },
});
let server = Arc::new(McpServer::builder(info).tool(echo).build().unwrap());
let _router = mcp_router(server);
```
