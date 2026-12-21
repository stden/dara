//! Wire protocol types, validated identifiers, and error definitions for Streamable HTTP MCP servers.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use thiserror::Error;

/// Supported Model Context Protocol revision identifiers for Streamable HTTP.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum McpProtocolVersion {
    /// Streamable HTTP revision `2025-06-18` (default).
    #[default]
    #[serde(rename = "2025-06-18")]
    V2025_06_18,
    /// Streamable HTTP revision `2025-03-26`.
    #[serde(rename = "2025-03-26")]
    V2025_03_26,
    /// Initial MCP specification `2024-11-05`.
    #[serde(rename = "2024-11-05")]
    V2024_11_05,
}

impl McpProtocolVersion {
    /// Canonical protocol version string transmitted in `Mcp-Protocol-Version`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::V2025_06_18 => "2025-06-18",
            Self::V2025_03_26 => "2025-03-26",
            Self::V2024_11_05 => "2024-11-05",
        }
    }

    /// All supported protocol revisions in preference order.
    #[must_use]
    pub const fn all() -> [Self; 3] {
        [Self::V2025_06_18, Self::V2025_03_26, Self::V2024_11_05]
    }

    /// Negotiate a requested protocol revision, falling back to `2025-06-18`.
    #[must_use]
    pub fn negotiate(requested: Option<&str>) -> Self {
        match requested.map(str::trim) {
            Some("2025-06-18") => Self::V2025_06_18,
            Some("2025-03-26") => Self::V2025_03_26,
            Some("2024-11-05") => Self::V2024_11_05,
            _ => Self::default(),
        }
    }
}

impl fmt::Display for McpProtocolVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Standard JSON-RPC 2.0 error codes returned by the MCP server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JsonRpcErrorCode {
    ParseError,
    InvalidRequest,
    MethodNotFound,
    InvalidParams,
    InternalError,
}

impl JsonRpcErrorCode {
    /// Numeric JSON-RPC 2.0 error code.
    #[must_use]
    pub const fn code(self) -> i64 {
        match self {
            Self::ParseError => -32700,
            Self::InvalidRequest => -32600,
            Self::MethodNotFound => -32601,
            Self::InvalidParams => -32602,
            Self::InternalError => -32603,
        }
    }
}

fn validate_non_empty_identifier(kind: &str, raw: &str) -> Result<String, McpServerError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(McpServerError::InvalidName(format!(
            "{kind} identifier must be non-empty without whitespace or control characters"
        )));
    }
    Ok(trimmed.to_string())
}

macro_rules! validated_ident {
    ($name:ident, $doc:literal, $label:literal) => {
        #[doc = $doc]
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            /// Validate and construct a new identifier.
            pub fn try_new(raw: &str) -> Result<Self, McpServerError> {
                Ok(Self(validate_non_empty_identifier($label, raw)?))
            }

            /// Borrow the identifier slice.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

validated_ident!(
    ToolName,
    "Validated MCP tool identifier (`#[serde(transparent)]`).",
    "tool"
);
validated_ident!(
    ResourceUri,
    "Validated MCP resource URI (`#[serde(transparent)]`).",
    "resource"
);
validated_ident!(
    PromptName,
    "Validated MCP prompt identifier (`#[serde(transparent)]`).",
    "prompt"
);

/// Server metadata advertised during `initialize` and `/.well-known/mcp.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerInfo {
    pub name: String,
    pub title: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_endpoint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oauth_protected_resource: Option<String>,
}

impl McpServerInfo {
    /// Construct required MCP server metadata.
    pub fn try_new(
        name: impl Into<String>,
        title: impl Into<String>,
        version: impl Into<String>,
    ) -> Result<Self, McpServerError> {
        let name = name.into().trim().to_string();
        let title = title.into().trim().to_string();
        let version = version.into().trim().to_string();
        if name.is_empty() || title.is_empty() || version.is_empty() {
            return Err(McpServerError::InvalidConfig(
                "name, title, and version must all be non-empty".to_string(),
            ));
        }
        Ok(Self {
            name,
            title,
            version,
            instructions: None,
            public_endpoint: None,
            oauth_protected_resource: None,
        })
    }

    /// Attach system usage instructions advertised in `initialize`.
    #[must_use]
    pub fn with_instructions(mut self, instructions: impl Into<String>) -> Self {
        let trimmed = instructions.into().trim().to_string();
        if !trimmed.is_empty() {
            self.instructions = Some(trimmed);
        }
        self
    }

    /// Attach the canonical public `/mcp` URL advertised in `/.well-known/mcp.json`.
    #[must_use]
    pub fn with_public_endpoint(mut self, endpoint: impl Into<String>) -> Self {
        let trimmed = endpoint.into().trim().to_string();
        if !trimmed.is_empty() {
            self.public_endpoint = Some(trimmed);
        }
        self
    }

    /// Attach an RFC 9728 OAuth protected-resource metadata URL.
    #[must_use]
    pub fn with_oauth_protected_resource(mut self, metadata_url: impl Into<String>) -> Self {
        let trimmed = metadata_url.into().trim().to_string();
        if !trimmed.is_empty() {
            self.oauth_protected_resource = Some(trimmed);
        }
        self
    }
}

/// Optional behavior hints attached to a [`ToolDefinition`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolAnnotations {
    pub read_only_hint: bool,
    pub destructive_hint: bool,
    pub idempotent_hint: bool,
    #[serde(default)]
    pub open_world_hint: bool,
}

impl ToolAnnotations {
    /// Annotations for read-only, idempotent query tools.
    #[must_use]
    pub const fn read_only() -> Self {
        Self {
            read_only_hint: true,
            destructive_hint: false,
            idempotent_hint: true,
            open_world_hint: false,
        }
    }

    /// Annotations for state-changing non-destructive write tools.
    #[must_use]
    pub const fn mutating() -> Self {
        Self {
            read_only_hint: false,
            destructive_hint: false,
            idempotent_hint: false,
            open_world_hint: false,
        }
    }

    /// Annotations for destructive write tools (e.g., delete or purge actions).
    #[must_use]
    pub const fn destructive() -> Self {
        Self {
            read_only_hint: false,
            destructive_hint: true,
            idempotent_hint: false,
            open_world_hint: false,
        }
    }

    /// Override the `openWorldHint` flag (for tools calling external services).
    #[must_use]
    pub const fn with_open_world(mut self, open_world: bool) -> Self {
        self.open_world_hint = open_world;
        self
    }
}

/// Derive a human-readable display title from a `snake_case` MCP tool name.
///
/// For example, `"list_site_ideas"` becomes `"List site ideas"`.
#[must_use]
pub fn humanize_tool_name(name: &str) -> String {
    let words = name.replace('_', " ");
    let mut chars = words.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// MCP tool schema definition exposed by `tools/list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolDefinition {
    pub name: ToolName,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub description: String,
    pub input_schema: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_schema: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotations: Option<ToolAnnotations>,
}

impl ToolDefinition {
    /// Populate `title` from [`humanize_tool_name`] when not already set.
    #[must_use]
    pub fn with_default_title(mut self) -> Self {
        if self.title.is_none() {
            self.title = Some(humanize_tool_name(self.name.as_str()));
        }
        self
    }
}

/// Single content item in a [`ToolResult`] or [`PromptMessage`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentBlock {
    Text { text: String },
}

/// Structured result returned by [`crate::McpTool::call`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolResult {
    pub content: Vec<ContentBlock>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structured_content: Option<Value>,
    pub is_error: bool,
}

impl ToolResult {
    /// Build a successful tool result carrying human-readable JSON text and, for JSON objects,
    /// `structuredContent` (per MCP specification, structured output must be an object).
    #[must_use]
    pub fn json(data: Value) -> Self {
        let text = serde_json::to_string_pretty(&data).unwrap_or_default();
        let structured_content = data.is_object().then_some(data);
        Self {
            content: vec![ContentBlock::Text { text }],
            structured_content,
            is_error: false,
        }
    }

    /// Build a successful plain-text tool result.
    #[must_use]
    pub fn text(message: impl Into<String>) -> Self {
        Self {
            content: vec![ContentBlock::Text {
                text: message.into(),
            }],
            structured_content: None,
            is_error: false,
        }
    }

    /// Build a tool-level error payload (`isError: true`).
    #[must_use]
    pub fn error(message: impl Into<String>) -> Self {
        Self {
            content: vec![ContentBlock::Text {
                text: message.into(),
            }],
            structured_content: None,
            is_error: true,
        }
    }
}

/// MCP resource descriptor returned by `resources/list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceDefinition {
    pub uri: ResourceUri,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub mime_type: String,
}

/// Text resource contents returned by `resources/read`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceContent {
    pub uri: ResourceUri,
    pub mime_type: String,
    pub text: String,
}

/// Role inside a rendered MCP prompt message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PromptRole {
    User,
    Assistant,
}

/// Named argument schema for an MCP prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptArgument {
    pub name: String,
    pub description: String,
    pub required: bool,
}

/// Prompt descriptor returned by `prompts/list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptDefinition {
    pub name: PromptName,
    pub description: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arguments: Vec<PromptArgument>,
}

/// Single message returned inside [`PromptResponse`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromptMessage {
    pub role: PromptRole,
    pub content: ContentBlock,
}

/// Rendered prompt response returned by `prompts/get`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromptResponse {
    pub description: String,
    pub messages: Vec<PromptMessage>,
}

/// Errors produced when configuring or dispatching to an [`crate::McpServer`].
#[derive(Debug, Error)]
pub enum McpServerError {
    #[error("invalid MCP server configuration: {0}")]
    InvalidConfig(String),
    #[error("invalid identifier: {0}")]
    InvalidName(String),
    #[error("duplicate MCP registration: {0}")]
    DuplicateRegistration(String),
    #[error("tool execution error: {0}")]
    ToolExecution(String),
    #[error("resource not found: {0}")]
    ResourceNotFound(String),
    #[error("prompt not found: {0}")]
    PromptNotFound(String),
    #[error("invalid parameters: {0}")]
    InvalidParams(String),
}

pub(crate) fn jsonrpc_ok(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    })
}

pub(crate) fn jsonrpc_err(id: Value, code: JsonRpcErrorCode, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code.code(),
            "message": message,
        },
    })
}
