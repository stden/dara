//! Constant-time equality checks for secrets.

use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

/// Compare two byte strings in constant time.
///
/// Both inputs are first reduced to fixed-size SHA-256 digests, which are then
/// compared with [`subtle::ConstantTimeEq`]. The result therefore leaks neither
/// the position of the first differing byte nor the length of either input.
#[must_use]
pub fn ct_eq(left: &[u8], right: &[u8]) -> bool {
    let left_digest = Sha256::digest(left);
    let right_digest = Sha256::digest(right);
    bool::from(left_digest.ct_eq(&right_digest))
}

/// Compare two strings in constant time; see [`ct_eq`].
///
/// Two empty strings compare equal: callers that treat a missing secret as an
/// empty string must reject the empty case themselves.
#[must_use]
pub fn ct_eq_str(left: &str, right: &str) -> bool {
    ct_eq(left.as_bytes(), right.as_bytes())
}
