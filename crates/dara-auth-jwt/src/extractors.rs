//! Axum request extractors for Bearer JWT authentication.

use std::sync::Arc;

use axum::{
    extract::{FromRef, FromRequestParts},
    http::{header::AUTHORIZATION, request::Parts, HeaderMap, StatusCode},
};

use crate::jwt::{verify_access_token, AccessClaims, JwtConfig};

/// Extract the raw token from an `Authorization: Bearer <token>` header.
#[must_use]
pub fn extract_bearer_token(headers: &HeaderMap) -> Option<&str> {
    let raw = headers.get(AUTHORIZATION)?.to_str().ok()?.trim();
    let (scheme, token) = raw.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let trimmed = token.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

/// Axum extractor that requires a valid Bearer JWT and yields [`AccessClaims`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthUser(pub AccessClaims);

impl<S> FromRequestParts<S> for AuthUser
where
    Arc<JwtConfig>: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = StatusCode;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let config = Arc::<JwtConfig>::from_ref(state);
        let token = extract_bearer_token(&parts.headers).ok_or(StatusCode::UNAUTHORIZED)?;
        let claims = verify_access_token(&config, token).map_err(|_| StatusCode::UNAUTHORIZED)?;
        Ok(Self(claims))
    }
}

/// Axum extractor that yields `Some(AccessClaims)` when a valid Bearer JWT is present,
/// or `None` when the header is absent or invalid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionalAuthUser(pub Option<AccessClaims>);

impl<S> FromRequestParts<S> for OptionalAuthUser
where
    Arc<JwtConfig>: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let config = Arc::<JwtConfig>::from_ref(state);
        let claims = extract_bearer_token(&parts.headers)
            .and_then(|token| verify_access_token(&config, token).ok());
        Ok(Self(claims))
    }
}
