//! Random URL-safe tokens from the operating-system CSPRNG.

use std::fmt::Display;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use thiserror::Error;

/// Smallest accepted token size: 16 bytes (128 bits) of entropy.
pub const MIN_TOKEN_BYTES: usize = 16;
/// Recommended token size: 32 bytes (256 bits), 43 base64url characters.
pub const DEFAULT_TOKEN_BYTES: usize = 32;

/// Errors returned when a random token cannot be produced.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum RandomError {
    /// The requested size is below [`MIN_TOKEN_BYTES`].
    #[error("random tokens need at least {minimum} bytes of entropy, got {requested}")]
    TooShort { requested: usize, minimum: usize },
    /// The entropy source reported a failure.
    #[error("entropy source failed: {0}")]
    Entropy(String),
}

/// Generate `bytes` random bytes from the operating system and encode them as
/// unpadded base64url (`[A-Za-z0-9_-]`).
///
/// Suitable for session identifiers, OAuth `state` and `nonce` values, CSRF
/// tokens, and authorization codes. Returns [`RandomError::TooShort`] when
/// `bytes` is below [`MIN_TOKEN_BYTES`].
pub fn random_token(bytes: usize) -> Result<String, RandomError> {
    random_token_with(bytes, getrandom::fill)
}

/// Variant of [`random_token`] that draws bytes from `fill`, so tests can supply
/// a deterministic or failing entropy source.
pub fn random_token_with<F, E>(bytes: usize, fill: F) -> Result<String, RandomError>
where
    F: FnOnce(&mut [u8]) -> Result<(), E>,
    E: Display,
{
    if bytes < MIN_TOKEN_BYTES {
        return Err(RandomError::TooShort {
            requested: bytes,
            minimum: MIN_TOKEN_BYTES,
        });
    }
    let mut buf = vec![0u8; bytes];
    fill(&mut buf)
        .map(|()| URL_SAFE_NO_PAD.encode(&buf))
        .map_err(|err| RandomError::Entropy(err.to_string()))
}
