//! Behaviour tests for `dara-crypto` using synthetic inputs and published test vectors.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::str::FromStr;

use dara_crypto::{
    ct_eq, ct_eq_str, escape_html, pkce, random_token, random_token_with, OpaqueToken, RandomError,
    TokenHash, TokenHashError, DEFAULT_TOKEN_BYTES, MIN_TOKEN_BYTES,
};

/// SHA-256 of the ASCII string `abc` (FIPS 180-2, appendix B.1).
const SHA256_ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
/// RFC 7636 appendix B verifier and its `S256` challenge.
const RFC7636_VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const RFC7636_CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

fn is_base64url(value: &str) -> bool {
    value
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[test]
fn ct_eq_matches_equal_inputs_only() {
    assert!(ct_eq(b"alice-secret", b"alice-secret"));
    assert!(ct_eq(b"", b""));
    assert!(!ct_eq(b"alice-secret", b"alice-secreT"));
    assert!(!ct_eq(b"alice-secret", b"alice"));
    assert!(!ct_eq(b"", b"alice"));
    // Inputs whose lengths differ by a multiple of 256 must not compare equal.
    assert!(!ct_eq(&[0u8; 256], b""));
}

#[test]
fn ct_eq_str_matches_byte_comparison() {
    assert!(ct_eq_str("acme-token", "acme-token"));
    assert!(ct_eq_str("", ""));
    assert!(!ct_eq_str("acme-token", "acme-tokem"));
    assert!(!ct_eq_str("acme-token", ""));
}

#[test]
fn random_token_is_unpadded_base64url_of_requested_length() {
    let token = random_token(DEFAULT_TOKEN_BYTES).unwrap();
    assert_eq!(token.len(), 43);
    assert!(is_base64url(&token));
    assert_ne!(token, random_token(DEFAULT_TOKEN_BYTES).unwrap());

    let short = random_token(MIN_TOKEN_BYTES).unwrap();
    assert_eq!(short.len(), 22);
    assert_eq!(random_token(48).unwrap().len(), 64);
}

#[test]
fn random_token_rejects_lengths_below_the_minimum() {
    let err = random_token(MIN_TOKEN_BYTES - 1).unwrap_err();
    assert_eq!(
        err,
        RandomError::TooShort {
            requested: MIN_TOKEN_BYTES - 1,
            minimum: MIN_TOKEN_BYTES,
        }
    );
    assert!(err.to_string().contains("at least 16 bytes"));
    assert!(matches!(
        random_token(0),
        Err(RandomError::TooShort { requested: 0, .. })
    ));
}

#[test]
fn random_token_with_uses_the_supplied_entropy_source() {
    let token = random_token_with(MIN_TOKEN_BYTES, |buf: &mut [u8]| {
        buf.fill(0xff);
        Ok::<(), String>(())
    })
    .unwrap();
    assert_eq!(token, "_____________________w");

    let err =
        random_token_with(MIN_TOKEN_BYTES, |_: &mut [u8]| Err("entropy unavailable")).unwrap_err();
    assert_eq!(err, RandomError::Entropy("entropy unavailable".to_string()));
    assert_eq!(
        err.to_string(),
        "entropy source failed: entropy unavailable"
    );
}

#[test]
fn token_hash_is_sha256_with_lowercase_hex_storage_form() {
    let hash = TokenHash::of("abc");
    assert_eq!(hash.to_hex(), SHA256_ABC);
    assert_eq!(hash.to_string(), SHA256_ABC);
    assert_eq!(format!("{hash:?}"), format!("TokenHash({SHA256_ABC})"));
    assert_eq!(hash.as_bytes().len(), 32);
    assert_eq!(TokenHash::from_bytes(*hash.as_bytes()), hash);
}

#[test]
fn token_hash_round_trips_through_hex() {
    let hash = TokenHash::of("acme-refresh-token");
    assert_eq!(TokenHash::from_hex(&hash.to_hex()), Ok(hash));
    assert_eq!(TokenHash::from_str(&hash.to_hex().to_uppercase()), Ok(hash));
    assert_eq!(TokenHash::from_hex("abc"), Err(TokenHashError));
    assert_eq!(TokenHash::from_hex(&"zz".repeat(32)), Err(TokenHashError));
    assert_eq!(
        TokenHashError.to_string(),
        "token hash must be 64 hexadecimal characters"
    );
}

#[test]
fn token_hash_verify_accepts_only_the_original_plaintext() {
    let hash = TokenHash::of("alice-session");
    assert!(hash.verify("alice-session"));
    assert!(!hash.verify("alice-session "));
    assert!(!hash.verify(""));
}

#[test]
fn opaque_token_returns_plaintext_and_matching_hash() {
    let (plaintext, hash) = OpaqueToken::generate().unwrap();
    assert_eq!(plaintext.len(), 43);
    assert!(is_base64url(&plaintext));
    assert!(hash.verify(&plaintext));
    assert_eq!(hash, TokenHash::of(&plaintext));

    let (other, other_hash) = OpaqueToken::generate().unwrap();
    assert_ne!(plaintext, other);
    assert_ne!(hash, other_hash);
}

#[test]
fn opaque_token_keeps_a_recognisable_prefix() {
    let (plaintext, hash) = OpaqueToken::generate_with_prefix("acme_pat_").unwrap();
    let body = plaintext.strip_prefix("acme_pat_").unwrap();
    assert_eq!(body.len(), 43);
    assert!(is_base64url(body));
    assert!(hash.verify(&plaintext));
    assert!(!hash.verify(body));
}

#[test]
fn pkce_matches_rfc7636_appendix_b() {
    assert_eq!(pkce::s256_challenge(RFC7636_VERIFIER), RFC7636_CHALLENGE);
    assert!(pkce::verify(RFC7636_VERIFIER, RFC7636_CHALLENGE));
    assert!(!pkce::verify(
        RFC7636_VERIFIER,
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cN"
    ));
}

#[test]
fn pkce_generated_verifier_is_valid_and_verifies() {
    let verifier = pkce::generate_verifier().unwrap();
    assert_eq!(verifier.len(), 43);
    assert!(pkce::is_valid_verifier(&verifier));
    let challenge = pkce::s256_challenge(&verifier);
    assert!(pkce::is_valid_challenge(&challenge));
    assert!(pkce::verify(&verifier, &challenge));
}

#[test]
fn pkce_verifier_rules_follow_rfc7636_section_4_1() {
    assert!(pkce::is_valid_verifier(&"a".repeat(43)));
    assert!(pkce::is_valid_verifier(&"Z".repeat(128)));
    assert!(pkce::is_valid_verifier(&format!("{}-._~", "a".repeat(40))));
    assert!(!pkce::is_valid_verifier(&"a".repeat(42)));
    assert!(!pkce::is_valid_verifier(&"a".repeat(129)));
    assert!(!pkce::is_valid_verifier(&format!("{}+", "a".repeat(42))));
    assert!(!pkce::is_valid_verifier(&format!("{}é", "a".repeat(42))));

    let too_short = "a".repeat(42);
    assert!(!pkce::verify(&too_short, &pkce::s256_challenge(&too_short)));
}

#[test]
fn pkce_challenge_shape_is_43_base64url_characters() {
    assert!(pkce::is_valid_challenge(RFC7636_CHALLENGE));
    assert!(!pkce::is_valid_challenge("short"));
    assert!(!pkce::is_valid_challenge(&"+".repeat(43)));
    assert!(!pkce::is_valid_challenge(&"a".repeat(44)));
}

#[test]
fn escape_html_covers_element_and_attribute_contexts() {
    assert_eq!(
        escape_html(r#"<a href="x" title='Acme & Co'>"#),
        "&lt;a href=&quot;x&quot; title=&#39;Acme &amp; Co&#39;&gt;"
    );
    assert_eq!(escape_html("Alice"), "Alice");
    assert_eq!(escape_html("café <b>"), "café &lt;b&gt;");
    assert_eq!(escape_html(""), "");
}
