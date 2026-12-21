//! [`CurrentUser`] and [`OptionalUser`] Axum extractors and session middleware.

use std::{convert::Infallible, sync::Arc};

use axum::{
    extract::{FromRequestParts, Request, State},
    http::request::Parts,
    middleware::Next,
    response::Response,
};

use crate::{
    config::{OidcError, OidcUser},
    cookies::read_cookie,
    routes::OidcState,
};

/// Authenticated user extractor returning `401 Unauthorized` when absent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurrentUser(pub OidcUser);

/// Optional authenticated user extractor returning `None` when absent or expired.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionalUser(pub Option<OidcUser>);

fn user_from_cookie(parts: &Parts, state: &OidcState) -> Option<OidcUser> {
    let raw = read_cookie(&parts.headers, &state.config.session_cookie_name)?;
    state.sessions.verify_session(raw).ok()
}

impl<S> FromRequestParts<S> for CurrentUser
where
    S: Send + Sync,
{
    type Rejection = OidcError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        if let Some(user) = parts.extensions.get::<OidcUser>().cloned() {
            return Ok(Self(user));
        }
        Err(OidcError::Unauthorized)
    }
}

impl<S> FromRequestParts<S> for OptionalUser
where
    S: Send + Sync,
{
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Ok(Self(parts.extensions.get::<OidcUser>().cloned()))
    }
}

/// Axum middleware verifying the signed session cookie (or `Authorization: Bearer <jwt>`)
/// and inserting [`OidcUser`] into request extensions for [`CurrentUser`] and [`OptionalUser`].
pub async fn oidc_session_middleware(
    State(state): State<Arc<OidcState>>,
    mut req: Request,
    next: Next,
) -> Response {
    let (mut parts, body) = req.into_parts();
    if let Some(user) = user_from_cookie(&parts, &state) {
        parts.extensions.insert(user);
    } else if let Some(bearer) = parts
        .headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .map(str::trim)
    {
        if let Ok(user) = state.sessions.verify_session(bearer) {
            parts.extensions.insert(user);
        }
    }
    req = Request::from_parts(parts, body);
    next.run(req).await
}
