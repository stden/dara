//! Telegram Login Widget HMAC-SHA256 signature and freshness verification.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::jwt::AuthError;

/// Payload returned by the Telegram Login Widget callback.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelegramAuthData {
    pub id: i64,
    pub first_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub photo_url: Option<String>,
    pub auth_date: i64,
    pub hash: String,
}

fn hmac_sha256_bytes(key: &[u8], message: &[u8]) -> [u8; 32] {
    const BLOCK_SIZE: usize = 64;
    let mut padded_key = [0u8; BLOCK_SIZE];
    padded_key[..key.len()].copy_from_slice(key);

    let mut o_pad = [0x5cu8; BLOCK_SIZE];
    let mut i_pad = [0x36u8; BLOCK_SIZE];
    for i in 0..BLOCK_SIZE {
        o_pad[i] ^= padded_key[i];
        i_pad[i] ^= padded_key[i];
    }

    let mut inner = Sha256::new();
    inner.update(i_pad);
    inner.update(message);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(o_pad);
    outer.update(inner_hash);
    outer.finalize().into()
}

/// Build the canonical newline-delimited Telegram data-check string sorted by key.
#[must_use]
pub fn telegram_data_check_string(data: &TelegramAuthData) -> String {
    let mut pairs: Vec<(&str, String)> = vec![
        ("auth_date", data.auth_date.to_string()),
        ("first_name", data.first_name.clone()),
        ("id", data.id.to_string()),
    ];
    if let Some(last_name) = &data.last_name {
        pairs.push(("last_name", last_name.clone()));
    }
    if let Some(photo_url) = &data.photo_url {
        pairs.push(("photo_url", photo_url.clone()));
    }
    if let Some(username) = &data.username {
        pairs.push(("username", username.clone()));
    }
    pairs.sort_by_key(|(k, _)| *k);
    pairs
        .into_iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Compute the expected lowercase hex Telegram Login Widget hash for `data` under `bot_token`.
#[must_use]
pub fn compute_telegram_hash(data: &TelegramAuthData, bot_token: &str) -> String {
    let secret_key = Sha256::digest(bot_token.as_bytes());
    let check_string = telegram_data_check_string(data);
    hex::encode(hmac_sha256_bytes(&secret_key, check_string.as_bytes()))
}

/// Verify a [`TelegramAuthData`] payload's freshness (`now_unix`, `max_age_secs`) and
/// constant-time HMAC-SHA256 signature against `bot_token`.
pub fn validate_telegram_auth(
    data: &TelegramAuthData,
    bot_token: &str,
    now_unix: i64,
    max_age_secs: i64,
) -> Result<(), AuthError> {
    if bot_token.trim().is_empty() {
        return Err(AuthError::InvalidConfig(
            "Telegram bot token must be non-empty".to_string(),
        ));
    }
    let age = now_unix.saturating_sub(data.auth_date);
    if age < 0 || age > max_age_secs {
        return Err(AuthError::InvalidTelegramAuth(
            "auth_date is expired or in the future".to_string(),
        ));
    }
    let expected = compute_telegram_hash(data, bot_token);
    let provided = data.hash.trim().to_ascii_lowercase();
    let matches = expected.len() == provided.len()
        && bool::from(expected.as_bytes().ct_eq(provided.as_bytes()));
    if !matches {
        return Err(AuthError::InvalidTelegramAuth(
            "HMAC signature mismatch".to_string(),
        ));
    }
    Ok(())
}
