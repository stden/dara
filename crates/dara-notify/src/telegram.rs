//! Telegram Bot API notifier (`sendMessage`) with HTML escaping, multi-chat fan-out, and chunking.

use std::{fmt, time::Duration};

use serde::{Deserialize, Serialize};
use serde_json::json;
use url::Url;

use crate::message::{
    escape_html, split_chunks, ChannelName, Notification, Notifier, NotifyError, NotifyFuture,
};

const DEFAULT_MAX_MESSAGE_CHARS: usize = 4096;
const DEFAULT_TELEGRAM_API_BASE: &str = "https://api.telegram.org";

/// Redacted Telegram Bot API token (`#[serde(transparent)]`).
#[derive(Clone, PartialEq, Eq)]
pub struct TelegramBotToken(String);

impl TelegramBotToken {
    /// Validate a non-empty Telegram bot token without whitespace or control characters.
    pub fn try_new(raw: &str) -> Result<Self, NotifyError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(NotifyError::InvalidConfig(
                "telegram bot token must be non-empty without whitespace".to_string(),
            ));
        }
        Ok(Self(trimmed.to_string()))
    }

    /// Borrow the raw bot token string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for TelegramBotToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TelegramBotToken([REDACTED])")
    }
}

/// Validated Telegram chat identifier (numeric ID or `@channel` handle).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TelegramChatId(String);

impl TelegramChatId {
    /// Validate a non-empty chat ID.
    pub fn try_new(raw: &str) -> Result<Self, NotifyError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
            return Err(NotifyError::InvalidConfig(
                "telegram chat_id must be non-empty".to_string(),
            ));
        }
        Ok(Self(trimmed.to_string()))
    }

    /// Borrow the chat ID slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for TelegramChatId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Formatting mode used when delivering messages to Telegram.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TelegramParseMode {
    Plain,
    #[default]
    Html,
}

/// Configuration for [`TelegramNotifier`].
#[derive(Debug, Clone)]
pub struct TelegramConfig {
    pub channel: ChannelName,
    pub bot_token: TelegramBotToken,
    pub chat_ids: Vec<TelegramChatId>,
    pub api_base: Url,
    pub parse_mode: TelegramParseMode,
    pub disable_web_page_preview: bool,
    pub max_message_chars: usize,
    pub timeout: Duration,
}

impl TelegramConfig {
    /// Construct a validated [`TelegramConfig`] targeting the official Bot API endpoint.
    pub fn try_new(
        channel: ChannelName,
        bot_token: TelegramBotToken,
        chat_ids: Vec<TelegramChatId>,
    ) -> Result<Self, NotifyError> {
        if chat_ids.is_empty() {
            return Err(NotifyError::InvalidConfig(
                "at least one Telegram chat_id is required".to_string(),
            ));
        }
        parse_api_url(DEFAULT_TELEGRAM_API_BASE).map(|api_base| Self {
            channel,
            bot_token,
            chat_ids,
            api_base,
            parse_mode: TelegramParseMode::Html,
            disable_web_page_preview: true,
            max_message_chars: DEFAULT_MAX_MESSAGE_CHARS,
            timeout: Duration::from_secs(10),
        })
    }

    /// Override the Bot API base URL (for tests or self-hosted Bot API servers).
    pub fn with_api_base(mut self, base: &str) -> Result<Self, NotifyError> {
        self.api_base = parse_api_url(base.trim_end_matches('/'))?;
        Ok(self)
    }

    /// Override parse mode (`Plain` vs `Html`).
    #[must_use]
    pub const fn with_parse_mode(mut self, mode: TelegramParseMode) -> Self {
        self.parse_mode = mode;
        self
    }

    /// Override maximum characters per `sendMessage` chunk (1..=4096).
    #[must_use]
    pub fn with_max_message_chars(mut self, limit: usize) -> Self {
        self.max_message_chars = limit.clamp(1, DEFAULT_MAX_MESSAGE_CHARS);
        self
    }
}

/// Telegram Bot API [`Notifier`] sending notifications to one or more chat IDs.
#[derive(Clone)]
pub struct TelegramNotifier {
    config: TelegramConfig,
    http: reqwest::Client,
}

impl TelegramNotifier {
    /// Construct a [`TelegramNotifier`] with a pooled `reqwest::Client`.
    pub fn try_new(config: TelegramConfig) -> Result<Self, NotifyError> {
        reqwest::Client::builder()
            .timeout(config.timeout)
            .build()
            .map(|http| Self::with_http_client(config, http))
            .map_err(NotifyError::from)
    }

    /// Construct a [`TelegramNotifier`] using an injected `reqwest::Client`.
    #[must_use]
    pub fn with_http_client(config: TelegramConfig, http: reqwest::Client) -> Self {
        Self { config, http }
    }

    /// Render a [`Notification`] according to configured `parse_mode`.
    #[must_use]
    pub fn render_message(&self, msg: &Notification) -> String {
        let mut out = match self.config.parse_mode {
            TelegramParseMode::Html => format!(
                "<b>[{}] {}</b>\n\n{}",
                escape_html(msg.severity.as_str()),
                escape_html(&msg.subject),
                escape_html(&msg.body)
            ),
            TelegramParseMode::Plain => {
                format!("[{}] {}\n\n{}", msg.severity, msg.subject, msg.body)
            }
        };
        if !msg.metadata.is_empty() {
            out.push('\n');
            for (k, v) in &msg.metadata {
                match self.config.parse_mode {
                    TelegramParseMode::Html => {
                        out.push_str(&format!(
                            "\n<code>{}</code>: {}",
                            escape_html(k),
                            escape_html(v)
                        ));
                    }
                    TelegramParseMode::Plain => {
                        out.push_str(&format!("\n{k}: {v}"));
                    }
                }
            }
        }
        out
    }
}

impl Notifier for TelegramNotifier {
    fn channel(&self) -> &ChannelName {
        &self.config.channel
    }

    fn send<'a>(&'a self, msg: &'a Notification) -> NotifyFuture<'a, Result<(), NotifyError>> {
        Box::pin(async move {
            let rendered = self.render_message(msg);
            let chunks = split_chunks(&rendered, self.config.max_message_chars);
            let base = self.config.api_base.as_str().trim_end_matches('/');
            let endpoint = format!("{base}/bot{}/sendMessage", self.config.bot_token.as_str());

            for chat_id in &self.config.chat_ids {
                for chunk in &chunks {
                    let mut map = serde_json::Map::new();
                    map.insert("chat_id".to_string(), json!(chat_id.as_str()));
                    map.insert("text".to_string(), json!(chunk));
                    map.insert(
                        "disable_web_page_preview".to_string(),
                        json!(self.config.disable_web_page_preview),
                    );
                    if self.config.parse_mode == TelegramParseMode::Html {
                        map.insert("parse_mode".to_string(), json!("HTML"));
                    }
                    let payload = serde_json::Value::Object(map);

                    let resp = self.http.post(&endpoint).json(&payload).send().await?;
                    let status = resp.status();
                    if !status.is_success() {
                        let body = resp.text().await.unwrap_or_default();
                        return Err(NotifyError::RemoteStatus {
                            channel: self.config.channel.to_string(),
                            status: status.as_u16(),
                            body,
                        });
                    }
                }
            }
            Ok(())
        })
    }
}

fn parse_api_url(raw: &str) -> Result<Url, NotifyError> {
    Url::parse(raw).map_err(|e| NotifyError::InvalidConfig(format!("invalid api_base URL: {e}")))
}
