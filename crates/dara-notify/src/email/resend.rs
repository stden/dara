//! Resend HTTP API transport (`POST /emails`), enabled by the `email-resend` feature.

use std::{fmt, time::Duration};

use serde::Serialize;
use url::Url;

use super::{EmailMessage, EmailTransport};
use crate::message::{parse_api_url, NotifyError, NotifyFuture};

const DEFAULT_RESEND_API_BASE: &str = "https://api.resend.com";
const RESEND_CHANNEL: &str = "resend";

/// Redacted Resend API key.
#[derive(Clone, PartialEq, Eq)]
pub struct ResendApiKey(String);

impl ResendApiKey {
    /// Validate a trimmed, non-empty key without whitespace or control characters.
    pub fn try_new(raw: &str) -> Result<Self, NotifyError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(NotifyError::InvalidConfig(
                "resend API key must be non-empty without whitespace".to_string(),
            ));
        }
        Ok(Self(trimmed.to_string()))
    }

    /// Borrow the raw key.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ResendApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ResendApiKey([REDACTED])")
    }
}

/// Configuration for [`ResendTransport`].
#[derive(Debug, Clone)]
pub struct ResendConfig {
    pub api_key: ResendApiKey,
    pub api_base: Url,
    pub timeout: Duration,
}

impl ResendConfig {
    /// Target the public Resend API with a 10 second timeout.
    pub fn try_new(api_key: ResendApiKey) -> Result<Self, NotifyError> {
        parse_api_url(DEFAULT_RESEND_API_BASE).map(|api_base| Self {
            api_key,
            api_base,
            timeout: Duration::from_secs(10),
        })
    }

    /// Override the API base URL (for tests or a proxy).
    pub fn with_api_base(mut self, base: &str) -> Result<Self, NotifyError> {
        self.api_base = parse_api_url(base.trim_end_matches('/'))?;
        Ok(self)
    }

    /// Override the request timeout.
    #[must_use]
    pub const fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
}

/// [`EmailTransport`] posting to the Resend `/emails` endpoint.
#[derive(Debug, Clone)]
pub struct ResendTransport {
    config: ResendConfig,
    http: reqwest::Client,
}

impl ResendTransport {
    /// Construct a transport with a pooled `reqwest::Client`.
    pub fn try_new(config: ResendConfig) -> Result<Self, NotifyError> {
        reqwest::Client::builder()
            .timeout(config.timeout)
            .build()
            .map(|http| Self::with_http_client(config, http))
            .map_err(NotifyError::from)
    }

    /// Construct a transport using an injected `reqwest::Client`.
    #[must_use]
    pub fn with_http_client(config: ResendConfig, http: reqwest::Client) -> Self {
        Self { config, http }
    }
}

#[derive(Serialize)]
struct ResendPayload<'a> {
    from: String,
    to: Vec<String>,
    subject: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    html: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reply_to: Option<String>,
}

impl<'a> ResendPayload<'a> {
    fn new(message: &'a EmailMessage) -> Self {
        Self {
            from: message.from().to_string(),
            to: message.to().iter().map(ToString::to_string).collect(),
            subject: message.subject(),
            text: message.text(),
            html: message.html(),
            reply_to: message.reply_to().map(ToString::to_string),
        }
    }
}

impl EmailTransport for ResendTransport {
    fn send_email<'a>(
        &'a self,
        message: &'a EmailMessage,
    ) -> NotifyFuture<'a, Result<(), NotifyError>> {
        Box::pin(async move {
            let base = self.config.api_base.as_str().trim_end_matches('/');
            let resp = self
                .http
                .post(format!("{base}/emails"))
                .bearer_auth(self.config.api_key.as_str())
                .json(&ResendPayload::new(message))
                .send()
                .await?;
            let status = resp.status();
            if !status.is_success() {
                return Err(NotifyError::RemoteStatus {
                    channel: RESEND_CHANNEL.to_string(),
                    status: status.as_u16(),
                    body: resp.text().await.unwrap_or_default(),
                });
            }
            Ok(())
        })
    }
}
