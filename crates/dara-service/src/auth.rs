//! Constant-time `BearerAuth` middleware and extractors built on `subtle::ConstantTimeEq`.

use std::sync::Arc;

use axum::{
    extract::{FromRequestParts, Request, State},
    http::{header, request::Parts, HeaderMap, HeaderValue},
    middleware::Next,
    response::{IntoResponse, Response},
};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::error::ApiError;

/// Compare two secret strings in constant time without leaking their lengths.
///
/// Both inputs are hashed with SHA-256 into fixed 32-byte digests and compared
/// with [`subtle::ConstantTimeEq`].
#[must_use]
pub fn constant_time_eq_str(left: &str, right: &str) -> bool {
    let left_digest = Sha256::digest(left.as_bytes());
    let right_digest = Sha256::digest(right.as_bytes());
    bool::from(left_digest.ct_eq(&right_digest))
}

/// Validated non-empty Bearer token secret.
#[derive(Clone)]
pub struct BearerToken {
    subject: String,
    digest: [u8; 32],
}

impl std::fmt::Debug for BearerToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BearerToken")
            .field("subject", &self.subject)
            .finish_non_exhaustive()
    }
}

impl BearerToken {
    /// Construct a named [`BearerToken`] storing only its SHA-256 digest in memory.
    ///
    /// Returns `None` if `secret` is empty or whitespace-only.
    #[must_use]
    pub fn new(subject: impl Into<String>, secret: &str) -> Option<Self> {
        let trimmed = secret.trim();
        if trimmed.is_empty() {
            return None;
        }
        let hash = Sha256::digest(trimmed.as_bytes());
        let mut digest = [0u8; 32];
        digest.copy_from_slice(&hash);
        Some(Self {
            subject: subject.into(),
            digest,
        })
    }

    /// Return the subject identifier associated with this token.
    #[must_use]
    pub fn subject(&self) -> &str {
        &self.subject
    }

    /// Verify a candidate token in constant time.
    #[must_use]
    pub fn matches(&self, candidate: &str) -> bool {
        let candidate_hash = Sha256::digest(candidate.as_bytes());
        bool::from(self.digest.ct_eq(candidate_hash.as_slice()))
    }
}

/// Authenticated subject inserted into request extensions by [`BearerAuth`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BearerSubject(pub String);

impl<S> FromRequestParts<S> for BearerSubject
where
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<Self>()
            .cloned()
            .ok_or_else(|| ApiError::unauthorized("missing authenticated bearer subject"))
    }
}

/// Extract a single `Bearer <token>` credential from HTTP headers.
///
/// Rejects requests with multiple `Authorization` headers, non-Bearer schemes,
/// or empty token values.
#[must_use]
pub fn extract_bearer_header(headers: &HeaderMap) -> Option<&str> {
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let header_val = values.next()?;
    if values.next().is_some() {
        return None;
    }
    let raw = header_val.to_str().ok()?.trim();
    let (scheme, rest) = raw.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let token = rest.trim();
    Some(token)
}

/// Validated HTTP `WWW-Authenticate` realm name (header-safe ASCII).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AuthRealm(String);

impl AuthRealm {
    /// Validate and construct an [`AuthRealm`], rejecting empty or header-unsafe values.
    #[must_use]
    pub fn try_new(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || HeaderValue::from_str(trimmed).is_err() {
            return None;
        }
        Some(Self(trimmed.to_string()))
    }

    /// Borrow the realm name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for AuthRealm {
    fn default() -> Self {
        Self("api".to_string())
    }
}

impl AsRef<str> for AuthRealm {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for AuthRealm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Constant-time static Bearer token authenticator for Axum routes.
#[derive(Debug, Clone)]
pub struct BearerAuth {
    tokens: Arc<Vec<BearerToken>>,
    realm: Arc<AuthRealm>,
}

impl BearerAuth {
    /// Create a [`BearerAuth`] guard accepting a single secret token for `"service"`.
    pub fn single(secret: &str) -> Option<Self> {
        Self::named("service", secret)
    }

    /// Create a [`BearerAuth`] guard with an explicit subject name and secret.
    pub fn named(subject: impl Into<String>, secret: &str) -> Option<Self> {
        let token = BearerToken::new(subject, secret)?;
        Some(Self::from_tokens(vec![token]))
    }

    /// Create a [`BearerAuth`] guard from multiple pre-validated [`BearerToken`] entries.
    #[must_use]
    pub fn from_tokens(tokens: Vec<BearerToken>) -> Self {
        Self {
            tokens: Arc::new(tokens),
            realm: Arc::new(AuthRealm::default()),
        }
    }

    /// Customize the `WWW-Authenticate` realm name.
    #[must_use]
    pub fn with_realm(mut self, realm: AuthRealm) -> Self {
        self.realm = Arc::new(realm);
        self
    }

    /// Verify `candidate` against all configured tokens without short-circuiting.
    #[must_use]
    pub fn authenticate(&self, candidate: &str) -> Option<BearerSubject> {
        let candidate_hash = Sha256::digest(candidate.as_bytes());
        let mut matched_index: Option<usize> = None;
        for (idx, entry) in self.tokens.iter().enumerate() {
            let eq = bool::from(entry.digest.ct_eq(candidate_hash.as_slice()));
            if eq && matched_index.is_none() {
                matched_index = Some(idx);
            }
        }
        matched_index.and_then(|idx| {
            self.tokens
                .get(idx)
                .map(|t| BearerSubject(t.subject.clone()))
        })
    }

    /// Axum middleware function usable with `axum::middleware::from_fn_with_state`.
    pub async fn middleware(State(auth): State<Self>, mut req: Request, next: Next) -> Response {
        let Some(candidate) = extract_bearer_header(req.headers()) else {
            return auth.unauthorized_response("Missing or malformed Bearer token");
        };
        let Some(subject) = auth.authenticate(candidate) else {
            return auth.unauthorized_response("Invalid Bearer token");
        };
        req.extensions_mut().insert(subject);
        next.run(req).await
    }

    fn unauthorized_response(&self, detail: &str) -> Response {
        let mut response = ApiError::unauthorized(detail).into_response();
        let challenge = format!("Bearer realm=\"{}\"", self.realm);
        response.headers_mut().extend(
            HeaderValue::from_str(&challenge)
                .ok()
                .map(|val| (header::WWW_AUTHENTICATE, val)),
        );
        response
    }
}
