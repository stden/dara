//! Signed JSON webhook notifier with Bearer or RFC 2104 HMAC-SHA256 authentication.

use std::{fmt, time::Duration};

use sha2::{Digest, Sha256};
use url::Url;

use crate::message::{ChannelName, Notification, Notifier, NotifyError, NotifyFuture};

/// Redacted shared secret for [`WebhookAuth`].
#[derive(Clone, PartialEq, Eq)]
pub struct WebhookSecret(String);

impl WebhookSecret {
    /// Validate a non-empty secret string.
    pub fn try_new(raw: &str) -> Result<Self, NotifyError> {
        if raw.trim().is_empty() {
            return Err(NotifyError::InvalidConfig(
                "webhook secret must be non-empty".to_string(),
            ));
        }
        Ok(Self(raw.to_string()))
    }

    /// Borrow the raw secret slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for WebhookSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("WebhookSecret([REDACTED])")
    }
}

/// Outgoing HTTP authentication mode attached by [`WebhookNotifier`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum WebhookAuth {
    #[default]
    None,
    Bearer(WebhookSecret),
    /// Sign raw JSON request bytes using RFC 2104 HMAC-SHA256 formatted as `sha256=<hex>`.
    HmacSha256 {
        header_name: String,
        secret: WebhookSecret,
    },
}

/// Compute lowercase hex-encoded RFC 2104 HMAC-SHA256 digest of `message` under `key`.
#[must_use]
pub fn hmac_sha256_hex(key: &[u8], message: &[u8]) -> String {
    const BLOCK_SIZE: usize = 64;
    let mut padded_key = [0u8; BLOCK_SIZE];
    if key.len() > BLOCK_SIZE {
        let digest = Sha256::digest(key);
        padded_key[..32].copy_from_slice(&digest);
    } else {
        padded_key[..key.len()].copy_from_slice(key);
    }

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
    hex::encode(outer.finalize())
}

/// Configuration for [`WebhookNotifier`].
#[derive(Debug, Clone)]
pub struct WebhookConfig {
    pub channel: ChannelName,
    pub endpoint: Url,
    pub auth: WebhookAuth,
    pub timeout: Duration,
}

impl WebhookConfig {
    /// Validate an HTTP or HTTPS webhook endpoint URL.
    pub fn try_new(channel: ChannelName, endpoint: &str) -> Result<Self, NotifyError> {
        let parsed = Url::parse(endpoint.trim())
            .map_err(|e| NotifyError::InvalidConfig(format!("invalid webhook URL: {e}")))?;
        if parsed.scheme() != "http" && parsed.scheme() != "https" {
            return Err(NotifyError::InvalidConfig(
                "webhook URL scheme must be http or https".to_string(),
            ));
        }
        Ok(Self {
            channel,
            endpoint: parsed,
            auth: WebhookAuth::None,
            timeout: Duration::from_secs(10),
        })
    }

    /// Configure authentication (`Bearer` or `HmacSha256`).
    #[must_use]
    pub fn with_auth(mut self, auth: WebhookAuth) -> Self {
        self.auth = auth;
        self
    }
}

/// JSON webhook [`Notifier`].
#[derive(Clone)]
pub struct WebhookNotifier {
    config: WebhookConfig,
    http: reqwest::Client,
}

impl WebhookNotifier {
    /// Construct a [`WebhookNotifier`] with a pooled `reqwest::Client`.
    pub fn try_new(config: WebhookConfig) -> Result<Self, NotifyError> {
        reqwest::Client::builder()
            .timeout(config.timeout)
            .build()
            .map(|http| Self::with_http_client(config, http))
            .map_err(NotifyError::from)
    }

    /// Construct a [`WebhookNotifier`] using an injected `reqwest::Client`.
    #[must_use]
    pub fn with_http_client(config: WebhookConfig, http: reqwest::Client) -> Self {
        Self { config, http }
    }
}

impl Notifier for WebhookNotifier {
    fn channel(&self) -> &ChannelName {
        &self.config.channel
    }

    fn send<'a>(&'a self, msg: &'a Notification) -> NotifyFuture<'a, Result<(), NotifyError>> {
        Box::pin(async move {
            let body_bytes = serde_json::to_vec(msg).unwrap_or_default();

            let mut req = self
                .http
                .post(self.config.endpoint.as_str())
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(body_bytes.clone());

            match &self.config.auth {
                WebhookAuth::None => {}
                WebhookAuth::Bearer(secret) => {
                    req = req.bearer_auth(secret.as_str());
                }
                WebhookAuth::HmacSha256 {
                    header_name,
                    secret,
                } => {
                    let sig = format!(
                        "sha256={}",
                        hmac_sha256_hex(secret.as_str().as_bytes(), &body_bytes)
                    );
                    req = req.header(header_name.as_str(), sig);
                }
            }

            let resp = req.send().await?;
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
