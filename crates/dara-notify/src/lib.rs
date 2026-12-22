#![forbid(unsafe_code)]
//! Async multi-channel notification delivery toolkit.
//!
//! Provides a unified [`Notifier`] trait backed by [`TelegramNotifier`] (Bot API with HTML
//! escaping and UTF-8 safe chunking), signed JSON [`WebhookNotifier`] (Bearer & RFC 2104
//! HMAC-SHA256), [`EmailNotifier`] (Resend or SMTP behind the `email-resend` / `email-smtp`
//! features), [`InMemoryNotifier`] test double, and bounded-concurrency [`FanoutDispatcher`].

pub mod dispatcher;
pub mod email;
pub mod message;
pub mod telegram;
pub mod webhook;

pub use dispatcher::{FanoutDispatcher, InMemoryNotifier};
pub use email::{
    EmailAddress, EmailBody, EmailMessage, EmailNotifier, EmailTransport, Mailbox, MAX_RECIPIENTS,
};
#[cfg(feature = "email-resend")]
pub use email::{ResendApiKey, ResendConfig, ResendTransport};
#[cfg(feature = "email-smtp")]
pub use email::{SmtpConfig, SmtpCredentials, SmtpSecurity, SmtpTransport};
pub use message::{
    escape_html, split_chunks, ChannelName, DeliveryOutcome, Notification, Notifier, NotifyError,
    NotifyFuture, Severity,
};
pub use telegram::{
    TelegramBotToken, TelegramChatId, TelegramConfig, TelegramNotifier, TelegramParseMode,
};
pub use webhook::{hmac_sha256_hex, WebhookAuth, WebhookConfig, WebhookNotifier, WebhookSecret};
