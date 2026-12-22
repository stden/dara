//! Cryptographic primitives, PKCE `S256` verification, redirect URI validation, and HTML escaping.
//!
//! The primitives delegate to [`dara_crypto`]; this module keeps the historical names.

use std::{
    net::IpAddr,
    time::{SystemTime, UNIX_EPOCH},
};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use url::Url;
use uuid::Uuid;

use crate::config::TokenHash;

/// Constant-time string comparison (re-exported from [`dara_crypto::ct_eq_str`]).
pub use dara_crypto::ct_eq_str as secrets_equal;
/// Escape untrusted text for HTML elements and quoted attributes (re-exported from [`dara_crypto`]).
pub use dara_crypto::escape_html;
/// Check that a challenge is 43 base64url characters (re-exported from [`dara_crypto::pkce`]).
pub use dara_crypto::pkce::is_valid_challenge as is_valid_s256_challenge;
/// Compute the RFC 7636 `S256` PKCE challenge (re-exported from [`dara_crypto::pkce`]).
pub use dara_crypto::pkce::s256_challenge as compute_s256_challenge;
/// Validate an RFC 7636 `code_verifier` and match it against a challenge (re-exported from [`dara_crypto::pkce`]).
pub use dara_crypto::pkce::verify as verify_pkce_s256;

/// Compute the lowercase hex-encoded SHA-256 digest of `value` wrapped as [`TokenHash`].
#[must_use]
pub fn hash_secret(value: &str) -> TokenHash {
    TokenHash::from_hex(&dara_crypto::TokenHash::of(value).to_hex())
}

/// Generate a 256-bit cryptographically random URL-safe base64 token.
///
/// Infallible for backward compatibility: it draws from two UUID v4 values, and the
/// `uuid` crate panics if the operating-system entropy source fails. New code should
/// prefer the fallible [`dara_crypto::random_token`].
#[must_use]
pub fn generate_opaque_token() -> String {
    let mut buf = [0u8; 32];
    let first = Uuid::new_v4();
    let second = Uuid::new_v4();
    buf[..16].copy_from_slice(first.as_bytes());
    buf[16..].copy_from_slice(second.as_bytes());
    URL_SAFE_NO_PAD.encode(buf)
}

/// Validate an OAuth 2.1 redirect URI:
/// - `https` scheme, OR `http` on loopback (`localhost`, `127.0.0.1`, `[::1]`)
/// - length `<= 2048`
/// - non-empty host, no `#fragment`, and no embedded userinfo credentials
#[must_use]
pub fn is_valid_redirect_uri(raw: &str) -> bool {
    if raw.is_empty() || raw.len() > 2048 {
        return false;
    }
    let Ok(url) = Url::parse(raw) else {
        return false;
    };
    let Some(host) = url.host_str() else {
        return false;
    };
    let is_loopback = host.eq_ignore_ascii_case("localhost")
        || host
            .trim_matches(['[', ']'])
            .parse::<IpAddr>()
            .is_ok_and(|ip| ip.is_loopback());
    let scheme_ok = url.scheme() == "https" || (url.scheme() == "http" && is_loopback);
    scheme_ok && url.fragment().is_none() && url.username().is_empty() && url.password().is_none()
}

pub(crate) fn unix_timestamp_secs() -> i64 {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    i64::try_from(secs).unwrap_or(i64::MAX)
}
