//! Opaque bearer tokens whose plaintext is shown once and whose SHA-256 is stored.

use std::{fmt, str::FromStr};

use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use thiserror::Error;

use crate::random::{random_token, RandomError, DEFAULT_TOKEN_BYTES};

const DIGEST_LEN: usize = 32;

/// SHA-256 digest of a token plaintext, safe to persist and index.
///
/// The stable storage form is 64 lowercase hexadecimal characters
/// ([`TokenHash::to_hex`], [`fmt::Display`]); [`TokenHash::from_hex`] and
/// [`FromStr`] parse it back (either case). Compare untrusted plaintext with
/// [`TokenHash::verify`], which runs in constant time.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TokenHash([u8; DIGEST_LEN]);

/// Error returned when a stored token hash is not 64 hexadecimal characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("token hash must be 64 hexadecimal characters")]
pub struct TokenHashError;

impl TokenHash {
    /// Hash a token plaintext with SHA-256.
    #[must_use]
    pub fn of(plaintext: &str) -> Self {
        Self(Sha256::digest(plaintext.as_bytes()).into())
    }

    /// Wrap a raw 32-byte SHA-256 digest (for example one loaded from a binary column).
    #[must_use]
    pub const fn from_bytes(digest: [u8; DIGEST_LEN]) -> Self {
        Self(digest)
    }

    /// Borrow the raw 32-byte digest.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; DIGEST_LEN] {
        &self.0
    }

    /// Encode the digest as 64 lowercase hexadecimal characters.
    #[must_use]
    pub fn to_hex(&self) -> String {
        hex::encode(self.0)
    }

    /// Parse the hexadecimal storage form produced by [`TokenHash::to_hex`].
    pub fn from_hex(encoded: &str) -> Result<Self, TokenHashError> {
        let mut digest = [0u8; DIGEST_LEN];
        hex::decode_to_slice(encoded, &mut digest)
            .map(|()| Self(digest))
            .map_err(|_| TokenHashError)
    }

    /// Check in constant time whether `plaintext` hashes to this digest.
    #[must_use]
    pub fn verify(&self, plaintext: &str) -> bool {
        bool::from(Self::of(plaintext).0.ct_eq(&self.0))
    }
}

impl fmt::Display for TokenHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl fmt::Debug for TokenHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TokenHash({self})")
    }
}

impl FromStr for TokenHash {
    type Err = TokenHashError;

    fn from_str(encoded: &str) -> Result<Self, Self::Err> {
        Self::from_hex(encoded)
    }
}

/// Issuer of opaque bearer tokens (API keys, refresh tokens, magic links).
///
/// Each call returns the plaintext, which is shown to the holder once, and its
/// [`TokenHash`], which is the only value the server stores.
#[derive(Debug, Clone, Copy)]
pub struct OpaqueToken;

impl OpaqueToken {
    /// Generate a token with [`DEFAULT_TOKEN_BYTES`] of entropy.
    pub fn generate() -> Result<(String, TokenHash), RandomError> {
        Self::generate_with_prefix("")
    }

    /// Generate a token whose plaintext starts with `prefix` (for example
    /// `acme_pat_`), which helps secret scanners and humans recognise it.
    /// The prefix is part of the hashed plaintext.
    pub fn generate_with_prefix(prefix: &str) -> Result<(String, TokenHash), RandomError> {
        random_token(DEFAULT_TOKEN_BYTES).map(|secret| {
            let plaintext = format!("{prefix}{secret}");
            let hash = TokenHash::of(&plaintext);
            (plaintext, hash)
        })
    }
}
