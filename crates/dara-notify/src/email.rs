//! Resend HTTP API email notifier implementing [`Notifier`].

use std::{fmt, time::Duration};

use serde::Serialize;
use url::Url;

use crate::message::{escape_html, ChannelName, Notification, Notifier, NotifyError, NotifyFuture};

const DEFAULT_RESEND_BASE: &str = "https://api.resend.com";

/// Redacted Resend API key (`re_...`).
#[derive(Clone, PartialEq, Eq)]
pub struct ResendApiKey(String);

impl ResendApiKey {
    /// Validate a non-empty API key without whitespace or control characters.
    pub fn try_new(raw: &str) -> Result<Self, NotifyError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(NotifyError::InvalidConfig(
                "Resend API key must be non-empty without whitespace".to_string(),
            ));
        }
        Ok(Self(trimmed.to_string()))
    }

    /// Borrow the raw API key slice.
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

/// Validated email address (`local@domain`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct EmailAddress(String);

impl EmailAddress {
    /// Validate a basic RFC email address without whitespace or control characters.
    pub fn try_new(raw: &str) -> Result<Self, NotifyError> {
        let trimmed = raw.trim();
        let valid_parts = trimmed
            .split_once('@')
            .is_some_and(|(local, domain)| !local.is_empty() && domain.contains('.'));
        if !valid_parts || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(NotifyError::InvalidConfig(format!(
                "invalid email address '{trimmed}'"
            )));
        }
        Ok(Self(trimmed.to_string()))
    }

    /// Borrow the email address slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for EmailAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Configuration for [`ResendNotifier`].
#[derive(Debug, Clone)]
pub struct ResendConfig {
    pub channel: ChannelName,
    pub api_key: ResendApiKey,
    pub from: EmailAddress,
    pub to: Vec<EmailAddress>,
    pub api_base: Url,
    pub timeout: Duration,
}

fn parse_api_base(base_url: &str) -> Result<Url, NotifyError> {
    let parsed = Url::parse(base_url.trim())
        .map_err(|e| NotifyError::InvalidConfig(format!("invalid Resend base URL: {e}")))?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err(NotifyError::InvalidConfig(
            "Resend base URL scheme must be http or https".to_string(),
        ));
    }
    Ok(parsed)
}

impl ResendConfig {
    /// Construct a [`ResendConfig`] targeting `https://api.resend.com`.
    pub fn try_new(
        channel: ChannelName,
        api_key: ResendApiKey,
        from: EmailAddress,
        to: Vec<EmailAddress>,
    ) -> Result<Self, NotifyError> {
        if to.is_empty() {
            return Err(NotifyError::InvalidConfig(
                "at least one email recipient is required".to_string(),
            ));
        }
        parse_api_base(DEFAULT_RESEND_BASE).map(|api_base| Self {
            channel,
            api_key,
            from,
            to,
            api_base,
            timeout: Duration::from_secs(10),
        })
    }

    /// Override the Resend API base URL (e.g., pointing to a local `wiremock` server in tests).
    pub fn with_api_base(mut self, base_url: &str) -> Result<Self, NotifyError> {
        self.api_base = parse_api_base(base_url)?;
        Ok(self)
    }

    /// Override the outbound HTTP timeout.
    #[must_use]
    pub const fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
}

#[derive(Serialize)]
struct ResendEmailPayload<'a> {
    from: &'a str,
    to: Vec<&'a str>,
    subject: String,
    text: String,
    html: String,
}

fn format_email_bodies(msg: &Notification) -> (String, String) {
    let mut text = format!("[{}] {}\n\n{}", msg.severity, msg.subject, msg.body);
    let mut html = format!(
        "<h2>[{}] {}</h2><p>{}</p>",
        escape_html(msg.severity.as_str()),
        escape_html(&msg.subject),
        escape_html(&msg.body).replace('\n', "<br/>")
    );
    if !msg.metadata.is_empty() {
        text.push_str("\n\nMetadata:\n");
        html.push_str("<ul>");
        for (key, value) in &msg.metadata {
            text.push_str(&format!("- {key}: {value}\n"));
            html.push_str(&format!(
                "<li><strong>{}</strong>: {}</li>",
                escape_html(key),
                escape_html(value)
            ));
        }
        html.push_str("</ul>");
    }
    (text, html)
}

/// Email [`Notifier`] backed by the Resend REST API (`POST /emails`).
#[derive(Clone)]
pub struct ResendNotifier {
    config: ResendConfig,
    http: reqwest::Client,
}

impl ResendNotifier {
    /// Construct a [`ResendNotifier`] with a pooled `reqwest::Client`.
    pub fn try_new(config: ResendConfig) -> Result<Self, NotifyError> {
        reqwest::Client::builder()
            .timeout(config.timeout)
            .build()
            .map(|http| Self::with_http_client(config, http))
            .map_err(NotifyError::from)
    }

    /// Construct a [`ResendNotifier`] using an injected `reqwest::Client`.
    #[must_use]
    pub fn with_http_client(config: ResendConfig, http: reqwest::Client) -> Self {
        Self { config, http }
    }
}

impl Notifier for ResendNotifier {
    fn channel(&self) -> &ChannelName {
        &self.config.channel
    }

    fn send<'a>(&'a self, msg: &'a Notification) -> NotifyFuture<'a, Result<(), NotifyError>> {
        Box::pin(async move {
            let endpoint = format!(
                "{}/emails",
                self.config.api_base.as_str().trim_end_matches('/')
            );
            let (text, html) = format_email_bodies(msg);
            let payload = ResendEmailPayload {
                from: self.config.from.as_str(),
                to: self.config.to.iter().map(EmailAddress::as_str).collect(),
                subject: format!("[{}] {}", msg.severity, msg.subject),
                text,
                html,
            };

            let resp = self
                .http
                .post(&endpoint)
                .bearer_auth(self.config.api_key.as_str())
                .json(&payload)
                .send()
                .await?;
            let status = resp.status();
            if !status.is_success() {
                let body = resp.text().await.unwrap_or_default();
                return Err(NotifyError::RemoteStatus {
                    channel: self.config.channel.to_string(),
                    status: status.as_u16(),
                    body,
                });
            }
            Ok(())
        })
    }
}
