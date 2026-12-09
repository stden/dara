//! Axum Streamable HTTP router and CORS/protocol headers for [`crate::McpServer`].

use std::sync::Arc;

use axum::{
    body::Bytes,
    extract::State,
    http::{header, HeaderMap, HeaderName, HeaderValue, Method, StatusCode},
    response::{IntoResponse, Response},
    routing::any,
    Json, Router,
};
use serde_json::Value;

use crate::{
    protocol::McpProtocolVersion,
    registry::{DispatchOutcome, McpRequestContext, McpServer},
};

const HEADER_SESSION_ID: HeaderName = HeaderName::from_static("mcp-session-id");
const HEADER_PROTOCOL_VERSION: HeaderName = HeaderName::from_static("mcp-protocol-version");
const HEADER_X_ROBOTS_TAG: HeaderName = HeaderName::from_static("x-robots-tag");

fn header_str<'a>(headers: &'a HeaderMap, name: &HeaderName) -> Option<&'a str> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn apply_mcp_headers(resp: &mut Response, protocol: McpProtocolVersion, session_id: Option<&str>) {
    let headers = resp.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        HEADER_X_ROBOTS_TAG,
        HeaderValue::from_static("noindex, nofollow"),
    );
    headers.insert(
        HEADER_PROTOCOL_VERSION,
        HeaderValue::from_static(protocol.as_str()),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, POST, DELETE, OPTIONS"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static(
            "Content-Type, Accept, Authorization, Mcp-Session-Id, MCP-Protocol-Version, Last-Event-Id",
        ),
    );
    headers.insert(
        header::ACCESS_CONTROL_EXPOSE_HEADERS,
        HeaderValue::from_static("Mcp-Session-Id, MCP-Protocol-Version"),
    );
    headers.insert(
        header::ACCESS_CONTROL_MAX_AGE,
        HeaderValue::from_static("3600"),
    );
    if let Some(val) = session_id.and_then(|s| HeaderValue::from_str(s).ok()) {
        headers.insert(HEADER_SESSION_ID, val);
    }
}

fn mcp_json_response(
    status: StatusCode,
    payload: Value,
    protocol: McpProtocolVersion,
    session_id: Option<&str>,
) -> Response {
    let mut resp = (status, Json(payload)).into_response();
    apply_mcp_headers(&mut resp, protocol, session_id);
    resp
}

async fn handle_mcp(
    State(server): State<Arc<McpServer>>,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let incoming_session = header_str(&headers, &HEADER_SESSION_ID).map(ToOwned::to_owned);
    let header_protocol =
        McpProtocolVersion::negotiate(header_str(&headers, &HEADER_PROTOCOL_VERSION));

    if method == Method::OPTIONS || method == Method::DELETE {
        let mut resp = StatusCode::NO_CONTENT.into_response();
        apply_mcp_headers(&mut resp, header_protocol, incoming_session.as_deref());
        return resp;
    }

    if method == Method::GET {
        let wants_sse = headers
            .get(header::ACCEPT)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|accept| accept.contains("text/event-stream"));
        if wants_sse {
            let mut resp = StatusCode::METHOD_NOT_ALLOWED.into_response();
            resp.headers_mut().insert(
                header::ALLOW,
                HeaderValue::from_static("POST, DELETE, OPTIONS"),
            );
            apply_mcp_headers(&mut resp, header_protocol, incoming_session.as_deref());
            return resp;
        }
        return mcp_json_response(
            StatusCode::OK,
            server.discovery_document(),
            header_protocol,
            incoming_session.as_deref(),
        );
    }

    if method != Method::POST {
        let mut resp = StatusCode::METHOD_NOT_ALLOWED.into_response();
        resp.headers_mut().insert(
            header::ALLOW,
            HeaderValue::from_static("GET, POST, DELETE, OPTIONS"),
        );
        apply_mcp_headers(&mut resp, header_protocol, incoming_session.as_deref());
        return resp;
    }

    let ctx = McpRequestContext::new(headers, incoming_session, header_protocol);
    tracing::debug!(method = "POST", protocol = %ctx.protocol_version, "dispatching MCP request");
    match server.dispatch_rpc(&ctx, &body).await {
        DispatchOutcome::Accepted {
            protocol_version,
            session_id,
        } => {
            let mut resp = StatusCode::ACCEPTED.into_response();
            apply_mcp_headers(&mut resp, protocol_version, session_id.as_deref());
            resp
        }
        DispatchOutcome::Json {
            payload,
            protocol_version,
            session_id,
        } => mcp_json_response(
            StatusCode::OK,
            payload,
            protocol_version,
            session_id.as_deref(),
        ),
    }
}

async fn handle_status(State(server): State<Arc<McpServer>>) -> Response {
    mcp_json_response(
        StatusCode::OK,
        server.status_document(),
        McpProtocolVersion::default(),
        None,
    )
}

async fn handle_discovery(State(server): State<Arc<McpServer>>) -> Response {
    mcp_json_response(
        StatusCode::OK,
        server.discovery_document(),
        McpProtocolVersion::default(),
        None,
    )
}

/// Build an Axum [`Router`] mounting `/mcp`, `/mcp/status`, and `/.well-known/mcp.json`.
pub fn mcp_router(server: Arc<McpServer>) -> Router {
    mcp_router_at(server, "/mcp")
}

/// Build an Axum [`Router`] mounting the Streamable HTTP endpoint at `mcp_path`,
/// `{mcp_path}/status`, and `/.well-known/mcp.json`.
pub fn mcp_router_at(server: Arc<McpServer>, mcp_path: &str) -> Router {
    let trimmed = mcp_path.trim_end_matches('/');
    let endpoint = if trimmed.is_empty() { "/mcp" } else { trimmed };
    let status_path = format!("{endpoint}/status");

    Router::new()
        .route(endpoint, any(handle_mcp))
        .route(&status_path, axum::routing::get(handle_status))
        .route(
            "/.well-known/mcp.json",
            axum::routing::get(handle_discovery),
        )
        .with_state(server)
}
