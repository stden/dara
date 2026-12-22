#![forbid(unsafe_code)]
//! Small security primitives shared by `dara` crates and services:
//!
//! - [`ct_eq`] / [`ct_eq_str`]: constant-time equality that leaks neither the
//!   position of the first mismatch nor the input lengths;
//! - [`random_token`]: unpadded base64url tokens from the operating-system CSPRNG;
//! - [`OpaqueToken`] / [`TokenHash`]: issue a bearer token once, store only its SHA-256;
//! - [`pkce`]: RFC 7636 `S256` verifier generation, challenge derivation, and verification;
//! - [`escape_html`]: escaping for HTML element content and quoted attributes.
//!
//! ```
//! use dara_crypto::{pkce, OpaqueToken, TokenHash};
//!
//! let (plaintext, hash) = OpaqueToken::generate_with_prefix("acme_")?;
//! let stored = hash.to_hex(); // persist this, show `plaintext` to the user once
//! let loaded: TokenHash = stored.parse().map_err(|_| "corrupt hash")?;
//! assert!(loaded.verify(&plaintext));
//!
//! let verifier = pkce::generate_verifier()?;
//! assert!(pkce::verify(&verifier, &pkce::s256_challenge(&verifier)));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod compare;
mod html;
pub mod pkce;
mod random;
mod token;

pub use compare::{ct_eq, ct_eq_str};
pub use html::escape_html;
pub use random::{
    random_token, random_token_with, RandomError, DEFAULT_TOKEN_BYTES, MIN_TOKEN_BYTES,
};
pub use token::{OpaqueToken, TokenHash, TokenHashError};
