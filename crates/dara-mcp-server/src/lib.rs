#![forbid(unsafe_code)]
//! Stateless Streamable HTTP Model Context Protocol (MCP) server toolkit for Axum.
//!
//! Exposes JSON-RPC 2.0 dispatch (`initialize`, `ping`, `tools/list`, `tools/call`,
//! `resources/list`, `resources/read`, `prompts/list`, `prompts/get`), batch requests,
//! `202 Accepted` notification handling, `/.well-known/mcp.json` discovery, and
//! Streamable HTTP protocol/CORS headers without locking applications to any storage or domain model.

pub mod protocol;
pub mod registry;
pub mod router;

pub use protocol::{
    ContentBlock, JsonRpcErrorCode, McpProtocolVersion, McpServerError, McpServerInfo,
    PromptArgument, PromptDefinition, PromptMessage, PromptName, PromptResponse, PromptRole,
    ResourceContent, ResourceDefinition, ResourceUri, ToolAnnotations, ToolDefinition, ToolName,
    ToolResult,
};
pub use registry::{
    BoxFuture, DispatchOutcome, McpPrompt, McpRequestContext, McpResource, McpServer,
    McpServerBuilder, McpTool,
};
pub use router::{mcp_router, mcp_router_at};
