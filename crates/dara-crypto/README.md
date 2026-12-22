# dara-crypto

Small security primitives shared by the `dara` crates and the services built on them:

- `ct_eq` / `ct_eq_str`: constant-time equality over SHA-256 digests, so neither the position of the first mismatch nor the input lengths leak.
- `random_token(bytes)`: unpadded base64url token from the operating-system CSPRNG (at least 16 bytes; 32 recommended). `random_token_with` accepts a custom entropy source for tests.
- `OpaqueToken::generate()` / `generate_with_prefix("acme_pat_")`: returns the plaintext to show once and its `TokenHash` to store.
- `TokenHash`: SHA-256 digest with a stable 64-character lowercase hex storage form (`to_hex`, `from_hex`, `Display`, `FromStr`), raw bytes (`as_bytes`, `from_bytes`), and constant-time `verify`.
- `pkce`: RFC 7636 `S256` helpers (`generate_verifier`, `s256_challenge`, `is_valid_verifier`, `is_valid_challenge`, `verify`).
- `escape_html`: escapes `& < > " '` for HTML element content and quoted attributes.

Randomness is fallible: entropy failures are returned as `RandomError` rather than panicking.

```rust
use dara_crypto::{ct_eq_str, escape_html, pkce, OpaqueToken, TokenHash};

// Issue an API key: show `plaintext` once, persist only `stored`.
let (plaintext, hash) = OpaqueToken::generate_with_prefix("acme_pat_")?;
let stored = hash.to_hex();

// Later, authenticate a presented key against the stored hash.
let loaded: TokenHash = stored.parse()?;
assert!(loaded.verify(&plaintext));

// PKCE for an OAuth 2.1 authorization-code flow.
let verifier = pkce::generate_verifier()?;
let challenge = pkce::s256_challenge(&verifier);
assert!(pkce::verify(&verifier, &challenge));

assert!(ct_eq_str("Alice", "Alice"));
assert_eq!(escape_html("<b>Acme & Co</b>"), "&lt;b&gt;Acme &amp; Co&lt;/b&gt;");
# Ok::<(), Box<dyn std::error::Error>>(())
```
