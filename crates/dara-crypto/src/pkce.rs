//! RFC 7636 Proof Key for Code Exchange with the `S256` method.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use sha2::{Digest, Sha256};

use crate::{
    compare::ct_eq_str,
    random::{random_token, RandomError, DEFAULT_TOKEN_BYTES},
};

/// Minimum `code_verifier` length (RFC 7636 section 4.1).
pub const VERIFIER_MIN_LEN: usize = 43;
/// Maximum `code_verifier` length (RFC 7636 section 4.1).
pub const VERIFIER_MAX_LEN: usize = 128;
/// Length of an `S256` `code_challenge`: unpadded base64url of a SHA-256 digest.
pub const CHALLENGE_LEN: usize = 43;

/// Generate a 43-character `code_verifier` carrying 256 bits of entropy.
pub fn generate_verifier() -> Result<String, RandomError> {
    random_token(DEFAULT_TOKEN_BYTES)
}

/// Derive the `S256` `code_challenge`: `BASE64URL(SHA256(ASCII(verifier)))`.
#[must_use]
pub fn s256_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

/// Check that `verifier` is 43 to 128 unreserved characters (`[A-Za-z0-9-._~]`).
#[must_use]
pub fn is_valid_verifier(verifier: &str) -> bool {
    (VERIFIER_MIN_LEN..=VERIFIER_MAX_LEN).contains(&verifier.len())
        && verifier
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'))
}

/// Check that `challenge` has the shape of an `S256` challenge: 43 base64url characters.
#[must_use]
pub fn is_valid_challenge(challenge: &str) -> bool {
    challenge.len() == CHALLENGE_LEN
        && challenge
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Verify a `code_verifier` against the stored `S256` `code_challenge`.
///
/// Rejects malformed verifiers, then compares the derived challenge in constant time.
#[must_use]
pub fn verify(verifier: &str, challenge: &str) -> bool {
    is_valid_verifier(verifier) && ct_eq_str(&s256_challenge(verifier), challenge)
}
