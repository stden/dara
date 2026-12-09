#![forbid(unsafe_code)]
//! OIDC / OAuth 2.0 login flow, JWKS verification, signed session cookies, and
//! [`CurrentUser`] / [`OptionalUser`] extractors for Axum.

pub mod config;
pub mod cookies;
pub mod extractors;
pub mod jwks;
pub mod routes;

pub use config::{
    ClientSecret, CookieSameSite, OidcClientId, OidcConfig, OidcEndpoints, OidcError, OidcUser,
    SessionSecret, SubjectId, TokenKind,
};
pub use cookies::SessionManager;
pub use extractors::{oidc_session_middleware, CurrentUser, OptionalUser};
pub use routes::{oidc_router, OidcState};
