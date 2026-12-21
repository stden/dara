#![forbid(unsafe_code)]
//! HS256 JWT authentication, Axum Bearer extractors, and Telegram Login Widget verification.

pub mod extractors;
pub mod jwt;
pub mod telegram;

pub use extractors::{extract_bearer_token, AuthUser, OptionalAuthUser};
pub use jwt::{
    create_access_token, create_access_token_at, create_refresh_token, create_refresh_token_with,
    now_unix_secs, verify_access_token, AccessClaims, AuthError, JwtConfig, JwtSecret,
};
pub use telegram::{
    compute_telegram_hash, telegram_data_check_string, validate_telegram_auth, TelegramAuthData,
};
