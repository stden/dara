//! Cryptographic primitives, PKCE `S256` verification, redirect URI validation, and HTML escaping.

use std::{
    net::IpAddr,
    time::{SystemTime, UNIX_EPOCH},
};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use url::Url;
use uuid::Uuid;

use crate::config::TokenHash;

/// Compute the lowercase hex-encoded SHA-256 digest of `value` wrapped as [`TokenHash`].
#[must_use]
pub fn hash_secret(value: &str) -> TokenHash {
    TokenHash::from_hex(&hex::encode(Sha256::digest(value.as_bytes())))
}

/// Constant-time string comparison via SHA-256 digests and [`subtle::ConstantTimeEq`].
#[must_use]
pub fn secrets_equal(left: &str, right: &str) -> bool {
    let lh = Sha256::digest(left.as_bytes());
    let rh = Sha256::digest(right.as_bytes());
    bool::from(lh.ct_eq(&rh))
}

/// Generate a 256-bit cryptographically random URL-safe base64 token.
#[must_use]
pub fn generate_opaque_token() -> String {
    let mut buf = [0u8; 32];
    let first = Uuid::new_v4();
    let second = Uuid::new_v4();
    buf[..16].copy_from_slice(first.as_bytes());
    buf[16..].copy_from_slice(second.as_bytes());
    URL_SAFE_NO_PAD.encode(buf)
}

/// Compute the RFC 7636 `S256` PKCE challenge for a `code_verifier`.
#[must_use]
pub fn compute_s256_challenge(code_verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(code_verifier.as_bytes()))
}

/// Validate that `challenge` is a 43-character base64url-encoded SHA-256 digest.
#[must_use]
pub fn is_valid_s256_challenge(challenge: &str) -> bool {
    challenge.len() == 43
        && challenge
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Validate RFC 7636 `code_verifier` characters and length (`43..=128`) and match against `challenge`.
#[must_use]
pub fn verify_pkce_s256(code_verifier: &str, expected_challenge: &str) -> bool {
    if !(43..=128).contains(&code_verifier.len()) {
        return false;
    }
    let allowed = code_verifier
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'));
    if !allowed {
        return false;
    }
    let computed = compute_s256_challenge(code_verifier);
    secrets_equal(&computed, expected_challenge)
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

/// Escape untrusted text for safe insertion into HTML elements and double-quoted attributes.
#[must_use]
pub fn escape_html(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}
