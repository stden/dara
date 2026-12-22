//! Core notification message model, `Notifier` trait, HTML escaping, and UTF-8 message chunking.

use std::{collections::BTreeMap, fmt, future::Future, pin::Pin};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use url::Url;

/// Boxed future alias returned by [`Notifier::send`].
pub type NotifyFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Severity classification carried on every [`Notification`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    #[default]
    Info,
    Warning,
    Critical,
}

impl Severity {
    /// Canonical lowercase label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Critical => "critical",
        }
    }
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Validated non-empty notification channel identifier (`#[serde(transparent)]`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ChannelName(String);

impl ChannelName {
    /// Validate and wrap a channel name.
    pub fn try_new(raw: &str) -> Result<Self, NotifyError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
            return Err(NotifyError::InvalidConfig(
                "channel name must be non-empty without control characters".to_string(),
            ));
        }
        Ok(Self(trimmed.to_string()))
    }

    /// Borrow the channel name slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for ChannelName {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ChannelName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Structured notification payload sent across channels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notification {
    pub subject: String,
    pub body: String,
    pub severity: Severity,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub metadata: BTreeMap<String, String>,
}

impl Notification {
    /// Construct a new [`Severity::Info`] notification.
    #[must_use]
    pub fn new(subject: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            subject: subject.into(),
            body: body.into(),
            severity: Severity::Info,
            metadata: BTreeMap::new(),
        }
    }

    /// Override notification severity.
    #[must_use]
    pub const fn with_severity(mut self, severity: Severity) -> Self {
        self.severity = severity;
        self
    }

    /// Attach a key/value metadata attribute.
    #[must_use]
    pub fn with_meta(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.metadata.insert(key.into(), value.into());
        self
    }
}

/// Errors returned by [`Notifier`] implementations.
#[derive(Debug, Error)]
pub enum NotifyError {
    #[error("invalid notification configuration: {0}")]
    InvalidConfig(String),
    #[error("notification HTTP transport failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("remote channel '{channel}' returned HTTP {status}: {body}")]
    RemoteStatus {
        channel: String,
        status: u16,
        body: String,
    },
    #[error("notification payload serialization failed: {0}")]
    Serialize(#[from] serde_json::Error),
    #[error("notification background task failed: {0}")]
    TaskPanicked(String),
    /// A non-HTTP transport such as SMTP failed; `retryable` reflects the transport's verdict.
    #[error("email transport '{channel}' failed: {message}")]
    Transport {
        channel: String,
        message: String,
        retryable: bool,
    },
}

impl NotifyError {
    /// Return `true` when the failure is transient (`reqwest` transport, `429`, `5xx`, or a
    /// retryable [`NotifyError::Transport`] failure).
    #[must_use]
    pub fn is_retryable(&self) -> bool {
        match self {
            Self::Http(_) => true,
            Self::RemoteStatus { status, .. } => *status == 429 || *status >= 500,
            Self::Transport { retryable, .. } => *retryable,
            Self::InvalidConfig(_) | Self::Serialize(_) | Self::TaskPanicked(_) => false,
        }
    }
}

/// Per-channel delivery result returned by [`crate::FanoutDispatcher::dispatch_all`].
#[derive(Debug)]
pub struct DeliveryOutcome {
    pub channel: ChannelName,
    pub result: Result<(), NotifyError>,
}

/// Async notification backend contract.
pub trait Notifier: Send + Sync {
    /// Logical channel identifier for logging and reporting.
    fn channel(&self) -> &ChannelName;

    /// Deliver `msg` to this channel.
    fn send<'a>(&'a self, msg: &'a Notification) -> NotifyFuture<'a, Result<(), NotifyError>>;
}

/// Parse an HTTP API base URL (shared by the HTTP-based channels).
pub(crate) fn parse_api_url(raw: &str) -> Result<Url, NotifyError> {
    Url::parse(raw).map_err(|e| NotifyError::InvalidConfig(format!("invalid api_base URL: {e}")))
}

/// Escape `&`, `<`, and `>` for Telegram HTML parse mode.
#[must_use]
pub fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            other => out.push(other),
        }
    }
    out
}

/// Split `text` into UTF-8 safe chunks of at most `max_chars` Unicode scalar values,
/// preferring newline boundaries when possible.
#[must_use]
pub fn split_chunks(text: &str, max_chars: usize) -> Vec<String> {
    let limit = max_chars.max(1);
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= limit {
        return vec![text.to_string()];
    }

    let mut chunks = Vec::new();
    let mut start = 0usize;
    while start < chars.len() {
        let hard_end = (start + limit).min(chars.len());
        let mut end = hard_end;
        if hard_end < chars.len() {
            let min_nl = start + limit / 2;
            for i in (min_nl..hard_end).rev() {
                if chars[i] == '\n' {
                    end = i + 1;
                    break;
                }
            }
        }
        let slice: String = chars[start..end].iter().collect();
        chunks.push(slice);
        start = end;
    }
    chunks
}
