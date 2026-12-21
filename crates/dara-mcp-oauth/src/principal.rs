//! [`McpPrincipal`] Axum extractor and Bearer authentication middleware for `/mcp` routes.

use std::sync::Arc;

use axum::{
    extract::{FromRequestParts, Request, State},
    http::{header, request::Parts, HeaderMap, HeaderValue, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;

use crate::{
    config::{ClientId, GrantId, McpOAuthConfig, OAuthErrorCode, Scope},
    crypto::hash_secret,
    handlers::McpOAuthState,
    headers::{apply_mcp_cors_headers, apply_popup_security_headers},
};

/// Authenticated OAuth 2.1 principal verified from a Bearer access token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpPrincipal {
    pub client_id: ClientId,
    pub grant_id: GrantId,
    pub subject: String,
    pub scopes: Vec<Scope>,
}

impl McpPrincipal {
    /// Returns `true` if the grant includes `required_scope`.
    #[must_use]
    pub fn has_scope(&self, required_scope: &str) -> bool {
        self.scopes.iter().any(|s| s.as_str() == required_scope)
    }

    /// Require `required_scope` or return a `403 Forbidden` [`McpAuthRejection`].
    pub fn require_scope(
        &self,
        config: &McpOAuthConfig,
        required_scope: &str,
    ) -> Result<(), McpAuthRejection> {
        if self.has_scope(required_scope) {
            Ok(())
        } else {
            Err(McpAuthRejection::insufficient_scope(config, required_scope))
        }
    }
}

/// RFC 6750 / RFC 9728 OAuth 2.1 Bearer authentication rejection response.
#[derive(Debug, Clone)]
pub struct McpAuthRejection {
    status: StatusCode,
    error: OAuthErrorCode,
    description: String,
    www_authenticate: String,
}

impl McpAuthRejection {
    /// Build a `401 Unauthorized` challenge pointing MCP clients to `resource_metadata`.
    #[must_use]
    pub fn unauthorized(config: &McpOAuthConfig, description: impl Into<String>) -> Self {
        let desc = description.into();
        let metadata_url = format!(
            "{}/.well-known/oauth-protected-resource{}",
            config.issuer_base(),
            config.resource_path()
        );
        let scopes = config
            .supported_scopes
            .iter()
            .map(Scope::as_str)
            .collect::<Vec<_>>()
            .join(" ");
        let www_authenticate = format!(
            "Bearer error=\"{}\", resource_metadata=\"{metadata_url}\", scope=\"{scopes}\"",
            OAuthErrorCode::InvalidToken.as_str()
        );
        Self {
            status: StatusCode::UNAUTHORIZED,
            error: OAuthErrorCode::InvalidToken,
            description: desc,
            www_authenticate,
        }
    }

    /// Build a `403 Forbidden` rejection when the token lacks `required_scope`.
    #[must_use]
    pub fn insufficient_scope(config: &McpOAuthConfig, required_scope: &str) -> Self {
        let metadata_url = format!(
            "{}/.well-known/oauth-protected-resource{}",
            config.issuer_base(),
            config.resource_path()
        );
        let www_authenticate = format!(
            "Bearer error=\"{}\", resource_metadata=\"{metadata_url}\", scope=\"{required_scope}\"",
            OAuthErrorCode::InsufficientScope.as_str()
        );
        Self {
            status: StatusCode::FORBIDDEN,
            error: OAuthErrorCode::InsufficientScope,
            description: format!("Missing required scope: {required_scope}"),
            www_authenticate,
        }
    }
}

impl IntoResponse for McpAuthRejection {
    fn into_response(self) -> Response {
        let mut res = (
            self.status,
            Json(json!({
                "error": self.error.as_str(),
                "error_description": self.description,
            })),
        )
            .into_response();
        res.headers_mut().extend(
            HeaderValue::from_str(&self.www_authenticate)
                .ok()
                .map(|val| (header::WWW_AUTHENTICATE, val)),
        );
        apply_mcp_cors_headers(res.headers_mut());
        apply_popup_security_headers(res.headers_mut());
        res
    }
}

fn extract_single_bearer(headers: &HeaderMap) -> Option<&str> {
    let mut all = headers.get_all(header::AUTHORIZATION).iter();
    let val = all.next()?;
    if all.next().is_some() {
        return None;
    }
    let raw = val.to_str().ok()?.trim();
    let (scheme, rest) = raw.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let token = rest.trim();
    if token.len() > 512 {
        None
    } else {
        Some(token)
    }
}

async fn verify_headers(
    state: &McpOAuthState,
    headers: &HeaderMap,
) -> Result<McpPrincipal, McpAuthRejection> {
    let Some(raw_token) = extract_single_bearer(headers) else {
        return Err(McpAuthRejection::unauthorized(
            &state.config,
            "Bearer access token required",
        ));
    };
    let hash = hash_secret(raw_token);
    let record = state
        .store
        .get_access_token(&hash)
        .await
        .ok()
        .flatten()
        .ok_or_else(|| {
            McpAuthRejection::unauthorized(&state.config, "Invalid or expired access token")
        })?;

    if record.resource != state.config.resource_url.as_str() {
        return Err(McpAuthRejection::unauthorized(
            &state.config,
            "Token audience does not match resource",
        ));
    }

    Ok(McpPrincipal {
        client_id: record.client_id,
        grant_id: record.grant_id,
        subject: record.subject,
        scopes: record.scopes,
    })
}

impl FromRequestParts<Arc<McpOAuthState>> for McpPrincipal {
    type Rejection = McpAuthRejection;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<McpOAuthState>,
    ) -> Result<Self, Self::Rejection> {
        if let Some(existing) = parts.extensions.get::<Self>() {
            return Ok(existing.clone());
        }
        verify_headers(state, &parts.headers).await
    }
}

/// Middleware enforcing a valid OAuth 2.1 Bearer access token on `/mcp` routes and
/// inserting [`McpPrincipal`] into request extensions (CORS `OPTIONS` preflights pass through).
pub async fn require_mcp_auth(
    State(state): State<Arc<McpOAuthState>>,
    mut req: Request,
    next: Next,
) -> Response {
    if req.method() == axum::http::Method::OPTIONS {
        return next.run(req).await;
    }
    match verify_headers(&state, req.headers()).await {
        Ok(principal) => {
            req.extensions_mut().insert(principal);
            next.run(req).await
        }
        Err(rejection) => rejection.into_response(),
    }
}
