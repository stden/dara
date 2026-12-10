//! Trait-based registry and JSON-RPC 2.0 dispatcher for Streamable HTTP MCP servers.

use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

use http::{Extensions, HeaderMap};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::protocol::{
    jsonrpc_err, jsonrpc_ok, JsonRpcErrorCode, McpProtocolVersion, McpServerError, McpServerInfo,
    PromptDefinition, PromptResponse, ResourceContent, ResourceDefinition, ToolDefinition,
    ToolResult,
};

/// Boxed future alias returned by [`McpTool`], [`McpResource`], and [`McpPrompt`].
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Synchronous authorization policy hook evaluated before invoking an [`McpTool`].
///
/// Returning `Err(message)` turns the tool call into a protocol-level `ToolResult::error(message)`
/// without running the underlying tool implementation.
pub type ToolPolicyFn =
    Arc<dyn Fn(&McpRequestContext, &ToolDefinition) -> Result<(), String> + Send + Sync>;

const DEFAULT_MAX_BATCH_SIZE: usize = 32;

enum Method<'a> {
    Initialize,
    Ping,
    ListTools,
    CallTool,
    ListResources,
    ReadResource,
    ListPrompts,
    GetPrompt,
    Unknown(&'a str),
}

impl<'a> From<&'a str> for Method<'a> {
    fn from(name: &'a str) -> Self {
        match name {
            "initialize" => Self::Initialize,
            "ping" => Self::Ping,
            "tools/list" => Self::ListTools,
            "tools/call" => Self::CallTool,
            "resources/list" => Self::ListResources,
            "resources/read" => Self::ReadResource,
            "prompts/list" => Self::ListPrompts,
            "prompts/get" => Self::GetPrompt,
            other => Self::Unknown(other),
        }
    }
}

/// HTTP context extracted from the incoming MCP request.
#[derive(Debug, Clone)]
pub struct McpRequestContext {
    pub headers: HeaderMap,
    pub session_id: Option<String>,
    pub protocol_version: McpProtocolVersion,
    pub extensions: Arc<Extensions>,
}

impl McpRequestContext {
    /// Create a request context from parsed headers, optional session ID, and protocol revision.
    #[must_use]
    pub fn new(
        headers: HeaderMap,
        session_id: Option<String>,
        protocol_version: McpProtocolVersion,
    ) -> Self {
        Self {
            headers,
            session_id,
            protocol_version,
            extensions: Arc::new(Extensions::new()),
        }
    }

    /// Attach HTTP request extensions (such as verified OAuth principals or request IDs).
    #[must_use]
    pub fn with_extensions(mut self, extensions: Extensions) -> Self {
        self.extensions = Arc::new(extensions);
        self
    }

    /// Retrieve an extension value inserted by upstream Axum middleware (e.g., `McpPrincipal`).
    #[must_use]
    pub fn extension<T: Send + Sync + 'static>(&self) -> Option<&T> {
        self.extensions.get::<T>()
    }
}

/// Asynchronous MCP tool handler.
pub trait McpTool: Send + Sync {
    /// Tool schema advertised in `tools/list`.
    fn definition(&self) -> &ToolDefinition;

    /// Execute `arguments` within `ctx`.
    fn call<'a>(
        &'a self,
        ctx: &'a McpRequestContext,
        arguments: Value,
    ) -> BoxFuture<'a, Result<ToolResult, McpServerError>>;
}

/// Asynchronous MCP read-only resource provider.
pub trait McpResource: Send + Sync {
    /// Resource metadata advertised in `resources/list`.
    fn definition(&self) -> &ResourceDefinition;

    /// Read the resource content for `ctx`.
    fn read<'a>(
        &'a self,
        ctx: &'a McpRequestContext,
    ) -> BoxFuture<'a, Result<ResourceContent, McpServerError>>;
}

/// Asynchronous MCP prompt template provider.
pub trait McpPrompt: Send + Sync {
    /// Prompt descriptor advertised in `prompts/list`.
    fn definition(&self) -> &PromptDefinition;

    /// Render the prompt with `arguments`.
    fn render<'a>(
        &'a self,
        ctx: &'a McpRequestContext,
        arguments: Value,
    ) -> BoxFuture<'a, Result<PromptResponse, McpServerError>>;
}

/// Result of dispatching a JSON-RPC 2.0 body through [`McpServer::dispatch_rpc`].
#[derive(Debug, Clone, PartialEq)]
pub enum DispatchOutcome {
    /// Notifications carry no JSON-RPC `id` and expect `202 Accepted` with no body.
    Accepted {
        protocol_version: McpProtocolVersion,
        session_id: Option<String>,
    },
    /// Standard JSON-RPC 2.0 response payload (`200 OK`).
    Json {
        payload: Value,
        protocol_version: McpProtocolVersion,
        session_id: Option<String>,
    },
}

/// Stateless Streamable HTTP MCP dispatcher holding registered tools, resources, and prompts.
#[derive(Clone)]
pub struct McpServer {
    info: McpServerInfo,
    tools: BTreeMap<String, Arc<dyn McpTool>>,
    resources: BTreeMap<String, Arc<dyn McpResource>>,
    prompts: BTreeMap<String, Arc<dyn McpPrompt>>,
    max_batch_size: usize,
    tool_policy: Option<ToolPolicyFn>,
}

/// Builder for [`McpServer`].
pub struct McpServerBuilder {
    info: McpServerInfo,
    tools: Vec<Arc<dyn McpTool>>,
    resources: Vec<Arc<dyn McpResource>>,
    prompts: Vec<Arc<dyn McpPrompt>>,
    max_batch_size: usize,
    tool_policy: Option<ToolPolicyFn>,
}

impl McpServer {
    /// Start building an [`McpServer`] with server metadata.
    #[must_use]
    pub fn builder(info: McpServerInfo) -> McpServerBuilder {
        McpServerBuilder {
            info,
            tools: Vec::new(),
            resources: Vec::new(),
            prompts: Vec::new(),
            max_batch_size: DEFAULT_MAX_BATCH_SIZE,
            tool_policy: None,
        }
    }

    /// Borrow configured [`McpServerInfo`].
    #[must_use]
    pub fn info(&self) -> &McpServerInfo {
        &self.info
    }

    /// Build discovery JSON suitable for `/.well-known/mcp.json` and `GET /mcp`.
    #[must_use]
    pub fn discovery_document(&self) -> Value {
        let versions: Vec<&str> = McpProtocolVersion::all()
            .into_iter()
            .map(McpProtocolVersion::as_str)
            .collect();
        let mut map = serde_json::Map::new();
        map.insert("name".to_string(), json!(self.info.name));
        map.insert("title".to_string(), json!(self.info.title));
        map.insert("version".to_string(), json!(self.info.version));
        map.insert(
            "mcpVersion".to_string(),
            json!(McpProtocolVersion::default().as_str()),
        );
        map.insert("transport".to_string(), json!("streamable-http"));
        map.insert("protocolVersions".to_string(), json!(versions));
        map.insert("tools".to_string(), json!(self.tools.len()));
        map.insert("resources".to_string(), json!(self.resources.len()));
        map.insert("prompts".to_string(), json!(self.prompts.len()));
        if let Some(endpoint) = &self.info.public_endpoint {
            map.insert("endpoint".to_string(), Value::String(endpoint.clone()));
        }
        if let Some(res_meta) = &self.info.oauth_protected_resource {
            map.insert(
                "authentication".to_string(),
                json!({
                    "type": "oauth2",
                    "resourceMetadata": res_meta,
                }),
            );
        }
        Value::Object(map)
    }

    /// Build status JSON suitable for `GET /mcp/status`.
    #[must_use]
    pub fn status_document(&self) -> Value {
        json!({
            "status": "ok",
            "name": self.info.name,
            "version": self.info.version,
            "protocolVersion": McpProtocolVersion::default().as_str(),
            "tools": self.tools.len(),
            "resources": self.resources.len(),
            "prompts": self.prompts.len(),
        })
    }

    /// Dispatch a single JSON-RPC 2.0 request object or batch array.
    pub async fn dispatch_rpc(&self, ctx: &McpRequestContext, body: &[u8]) -> DispatchOutcome {
        let parsed: Value = match serde_json::from_slice(body) {
            Ok(v) => v,
            Err(_) => {
                return DispatchOutcome::Json {
                    payload: jsonrpc_err(Value::Null, JsonRpcErrorCode::ParseError, "Parse error"),
                    protocol_version: ctx.protocol_version,
                    session_id: ctx.session_id.clone(),
                };
            }
        };

        if let Value::Array(items) = parsed {
            return self.dispatch_batch(ctx, items).await;
        }

        let mut protocol = ctx.protocol_version;
        let mut session_id = ctx.session_id.clone();
        match self
            .dispatch_single(ctx, parsed, &mut protocol, &mut session_id)
            .await
        {
            Some(payload) => DispatchOutcome::Json {
                payload,
                protocol_version: protocol,
                session_id,
            },
            None => DispatchOutcome::Accepted {
                protocol_version: protocol,
                session_id,
            },
        }
    }

    async fn dispatch_batch(&self, ctx: &McpRequestContext, items: Vec<Value>) -> DispatchOutcome {
        if items.is_empty() || items.len() > self.max_batch_size {
            return DispatchOutcome::Json {
                payload: jsonrpc_err(
                    Value::Null,
                    JsonRpcErrorCode::InvalidRequest,
                    "Invalid batch size",
                ),
                protocol_version: ctx.protocol_version,
                session_id: ctx.session_id.clone(),
            };
        }

        let mut protocol = ctx.protocol_version;
        let mut session_id = ctx.session_id.clone();
        let mut responses = Vec::with_capacity(items.len());

        for item in items {
            if let Some(reply) = self
                .dispatch_single(ctx, item, &mut protocol, &mut session_id)
                .await
            {
                responses.push(reply);
            }
        }

        if responses.is_empty() {
            DispatchOutcome::Accepted {
                protocol_version: protocol,
                session_id,
            }
        } else {
            DispatchOutcome::Json {
                payload: Value::Array(responses),
                protocol_version: protocol,
                session_id,
            }
        }
    }

    async fn dispatch_single(
        &self,
        ctx: &McpRequestContext,
        req: Value,
        out_protocol: &mut McpProtocolVersion,
        out_session_id: &mut Option<String>,
    ) -> Option<Value> {
        let Some(obj) = req.as_object() else {
            return Some(jsonrpc_err(
                Value::Null,
                JsonRpcErrorCode::InvalidRequest,
                "Invalid Request",
            ));
        };
        let has_v2 = obj.get("jsonrpc").and_then(Value::as_str) == Some("2.0");
        let rpc_method = obj.get("method").and_then(Value::as_str);
        let id_opt = obj.get("id").cloned();

        let method = match (has_v2, rpc_method) {
            (true, Some(m)) => m,
            _ => {
                let err_id = id_opt.unwrap_or(Value::Null);
                return Some(jsonrpc_err(
                    err_id,
                    JsonRpcErrorCode::InvalidRequest,
                    "Invalid Request",
                ));
            }
        };

        // JSON-RPC 2.0 notifications omit `id` and produce no response entry.
        let id = id_opt?;

        let params = obj
            .get("params")
            .cloned()
            .unwrap_or_else(|| Value::Object(serde_json::Map::new()));

        let payload = match Method::from(method) {
            Method::Initialize => {
                let negotiated = McpProtocolVersion::negotiate(
                    params.get("protocolVersion").and_then(Value::as_str),
                );
                *out_protocol = negotiated;
                if out_session_id.is_none() {
                    *out_session_id = Some(Uuid::new_v4().to_string());
                }
                jsonrpc_ok(id, self.initialize_payload(negotiated))
            }
            Method::Ping => jsonrpc_ok(id, json!({})),
            Method::ListTools => {
                let defs: Vec<&ToolDefinition> =
                    self.tools.values().map(|t| t.definition()).collect();
                jsonrpc_ok(id, json!({ "tools": defs }))
            }
            Method::CallTool => self.handle_tool_call(ctx, id, &params).await,
            Method::ListResources => {
                let defs: Vec<&ResourceDefinition> =
                    self.resources.values().map(|r| r.definition()).collect();
                jsonrpc_ok(id, json!({ "resources": defs }))
            }
            Method::ReadResource => self.handle_resource_read(ctx, id, &params).await,
            Method::ListPrompts => {
                let defs: Vec<&PromptDefinition> =
                    self.prompts.values().map(|p| p.definition()).collect();
                jsonrpc_ok(id, json!({ "prompts": defs }))
            }
            Method::GetPrompt => self.handle_prompt_get(ctx, id, &params).await,
            Method::Unknown(unknown) => jsonrpc_err(
                id,
                JsonRpcErrorCode::MethodNotFound,
                &format!("Method not found: {unknown}"),
            ),
        };

        Some(payload)
    }

    fn initialize_payload(&self, protocol: McpProtocolVersion) -> Value {
        let mut map = serde_json::Map::new();
        map.insert(
            "protocolVersion".to_string(),
            Value::String(protocol.as_str().to_string()),
        );
        map.insert(
            "capabilities".to_string(),
            json!({
                "tools": { "listChanged": false },
                "resources": { "subscribe": false, "listChanged": false },
                "prompts": { "listChanged": false },
            }),
        );
        map.insert(
            "serverInfo".to_string(),
            json!({
                "name": self.info.name,
                "title": self.info.title,
                "version": self.info.version,
            }),
        );
        if let Some(instructions) = &self.info.instructions {
            map.insert(
                "instructions".to_string(),
                Value::String(instructions.clone()),
            );
        }
        Value::Object(map)
    }

    async fn handle_tool_call(&self, ctx: &McpRequestContext, id: Value, params: &Value) -> Value {
        let Some(name) = params.get("name").and_then(Value::as_str) else {
            return jsonrpc_err(id, JsonRpcErrorCode::InvalidParams, "Missing tool name");
        };
        let Some(tool) = self.tools.get(name) else {
            return jsonrpc_ok(
                id,
                serde_json::to_value(ToolResult::error(format!("Unknown tool: {name}")))
                    .unwrap_or(Value::Null),
            );
        };
        if let Some(reason) = self
            .tool_policy
            .as_ref()
            .and_then(|policy| policy(ctx, tool.definition()).err())
        {
            return jsonrpc_ok(
                id,
                serde_json::to_value(ToolResult::error(reason)).unwrap_or(Value::Null),
            );
        }
        let args = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| Value::Object(serde_json::Map::new()));
        let res = match tool.call(ctx, args).await {
            Ok(out) => out,
            Err(err) => ToolResult::error(err.to_string()),
        };
        jsonrpc_ok(id, serde_json::to_value(res).unwrap_or(Value::Null))
    }

    async fn handle_resource_read(
        &self,
        ctx: &McpRequestContext,
        id: Value,
        params: &Value,
    ) -> Value {
        let Some(uri) = params.get("uri").and_then(Value::as_str) else {
            return jsonrpc_err(id, JsonRpcErrorCode::InvalidParams, "Missing resource uri");
        };
        let Some(resource) = self.resources.get(uri) else {
            return jsonrpc_err(
                id,
                JsonRpcErrorCode::InvalidParams,
                &format!("Unknown resource: {uri}"),
            );
        };
        match resource.read(ctx).await {
            Ok(content) => jsonrpc_ok(id, json!({ "contents": [content] })),
            Err(err) => jsonrpc_err(id, JsonRpcErrorCode::InternalError, &err.to_string()),
        }
    }

    async fn handle_prompt_get(&self, ctx: &McpRequestContext, id: Value, params: &Value) -> Value {
        let Some(name) = params.get("name").and_then(Value::as_str) else {
            return jsonrpc_err(id, JsonRpcErrorCode::InvalidParams, "Missing prompt name");
        };
        let Some(prompt) = self.prompts.get(name) else {
            return jsonrpc_err(
                id,
                JsonRpcErrorCode::InvalidParams,
                &format!("Unknown prompt: {name}"),
            );
        };
        let args = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| Value::Object(serde_json::Map::new()));
        match prompt.render(ctx, args).await {
            Ok(rendered) => jsonrpc_ok(id, serde_json::to_value(rendered).unwrap_or(Value::Null)),
            Err(err) => jsonrpc_err(id, JsonRpcErrorCode::InvalidParams, &err.to_string()),
        }
    }
}

impl McpServerBuilder {
    /// Register an [`McpTool`].
    #[must_use]
    pub fn tool(mut self, tool: Arc<dyn McpTool>) -> Self {
        self.tools.push(tool);
        self
    }

    /// Register an [`McpResource`].
    #[must_use]
    pub fn resource(mut self, resource: Arc<dyn McpResource>) -> Self {
        self.resources.push(resource);
        self
    }

    /// Register an [`McpPrompt`].
    #[must_use]
    pub fn prompt(mut self, prompt: Arc<dyn McpPrompt>) -> Self {
        self.prompts.push(prompt);
        self
    }

    /// Set the maximum JSON-RPC batch size allowed per HTTP POST (default `32`).
    #[must_use]
    pub fn max_batch_size(mut self, limit: usize) -> Self {
        self.max_batch_size = limit;
        self
    }

    /// Attach a pre-call authorization policy evaluated before every tool execution.
    #[must_use]
    pub fn with_tool_policy<F>(mut self, policy: F) -> Self
    where
        F: Fn(&McpRequestContext, &ToolDefinition) -> Result<(), String> + Send + Sync + 'static,
    {
        self.tool_policy = Some(Arc::new(policy));
        self
    }

    /// Validate registrations and build the immutable [`McpServer`].
    pub fn build(self) -> Result<McpServer, McpServerError> {
        if self.max_batch_size == 0 {
            return Err(McpServerError::InvalidConfig(
                "max_batch_size must be at least 1".to_string(),
            ));
        }
        let mut tools = BTreeMap::new();
        for tool in self.tools {
            let key = tool.definition().name.as_str().to_string();
            if tools.insert(key.clone(), tool).is_some() {
                return Err(McpServerError::DuplicateRegistration(format!(
                    "tool '{key}'"
                )));
            }
        }
        let mut resources = BTreeMap::new();
        for resource in self.resources {
            let key = resource.definition().uri.as_str().to_string();
            if resources.insert(key.clone(), resource).is_some() {
                return Err(McpServerError::DuplicateRegistration(format!(
                    "resource '{key}'"
                )));
            }
        }
        let mut prompts = BTreeMap::new();
        for prompt in self.prompts {
            let key = prompt.definition().name.as_str().to_string();
            if prompts.insert(key.clone(), prompt).is_some() {
                return Err(McpServerError::DuplicateRegistration(format!(
                    "prompt '{key}'"
                )));
            }
        }
        Ok(McpServer {
            info: self.info,
            tools,
            resources,
            prompts,
            max_batch_size: self.max_batch_size,
            tool_policy: self.tool_policy,
        })
    }
}
