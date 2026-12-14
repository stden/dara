//! Popup-safe CORS, COOP, CORP, COEP, and CSP headers for web-based MCP OAuth clients.
//!
//! Web MCP connectors open `/authorize` -> `/consent` in a popup window. Strict
//! `Cross-Origin-Opener-Policy: same-origin` breaks `window.opener` so the client
//! callback page cannot signal the parent tab to run `/token`. Setting
//! `Cross-Origin-Opener-Policy: unsafe-none` and `Cross-Origin-Resource-Policy: cross-origin`
//! preserves popup postMessage handshakes while maintaining `no-store` and `nosniff`.

use axum::{
    extract::Request,
    http::{header, HeaderMap, HeaderName, HeaderValue, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};

const COOP_HEADER: HeaderName = HeaderName::from_static("cross-origin-opener-policy");
const COEP_HEADER: HeaderName = HeaderName::from_static("cross-origin-embedder-policy");
const CORP_HEADER: HeaderName = HeaderName::from_static("cross-origin-resource-policy");

/// Apply MCP CORS headers permitting Streamable HTTP session and protocol headers.
pub fn apply_mcp_cors_headers(headers: &mut HeaderMap) {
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
            "Authorization, Content-Type, Accept, MCP-Protocol-Version, MCP-Session-Id, Last-Event-ID",
        ),
    );
    headers.insert(
        header::ACCESS_CONTROL_EXPOSE_HEADERS,
        HeaderValue::from_static(
            "WWW-Authenticate, MCP-Session-Id, MCP-Protocol-Version, Retry-After",
        ),
    );
    headers.insert(
        header::ACCESS_CONTROL_MAX_AGE,
        HeaderValue::from_static("600"),
    );
}

/// Apply popup-compatible security headers (`COOP: unsafe-none`, `CORP: cross-origin`,
/// `Cache-Control: no-store`, `X-Content-Type-Options: nosniff`, and baseline CSP).
pub fn apply_popup_security_headers(headers: &mut HeaderMap) {
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(COOP_HEADER, HeaderValue::from_static("unsafe-none"));
    headers.insert(COEP_HEADER, HeaderValue::from_static("unsafe-none"));
    headers.insert(CORP_HEADER, HeaderValue::from_static("cross-origin"));
    if !headers.contains_key(header::REFERRER_POLICY) {
        headers.insert(
            header::REFERRER_POLICY,
            HeaderValue::from_static("no-referrer"),
        );
    }
    if !headers.contains_key(header::CONTENT_SECURITY_POLICY) {
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(
                "default-src 'none'; style-src 'unsafe-inline'; form-action *; frame-ancestors 'none'; base-uri 'none'",
            ),
        );
    }
}

/// Axum middleware answering `OPTIONS` preflights with `204 No Content` and attaching
/// MCP CORS + popup-safe COOP/CORP/CSP headers to all responses.
pub async fn mcp_popup_headers(req: Request, next: Next) -> Response {
    if req.method() == Method::OPTIONS {
        let mut res = StatusCode::NO_CONTENT.into_response();
        apply_mcp_cors_headers(res.headers_mut());
        apply_popup_security_headers(res.headers_mut());
        return res;
    }
    let mut res = next.run(req).await;
    apply_mcp_cors_headers(res.headers_mut());
    apply_popup_security_headers(res.headers_mut());
    res
}
