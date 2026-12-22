//! SMTP transport built on `lettre`, enabled by the `email-smtp` feature.

use std::{fmt, time::Duration};

use lettre::{
    message::{Mailbox as LettreMailbox, MultiPart, SinglePart},
    transport::smtp::{authentication::Credentials, AsyncSmtpTransportBuilder},
    Address, AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
};

use super::{EmailBody, EmailMessage, EmailTransport, Mailbox};
use crate::message::{NotifyError, NotifyFuture};

const SMTP_CHANNEL: &str = "smtp";

/// Connection security for [`SmtpTransport`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SmtpSecurity {
    /// Plain connection upgraded with mandatory `STARTTLS` (submission port 587).
    #[default]
    StartTls,
    /// TLS from the first byte (port 465).
    ImplicitTls,
    /// Unencrypted SMTP for a local relay (port 25). Credentials are refused in this mode.
    Plaintext,
}

impl SmtpSecurity {
    /// Conventional port for this mode.
    #[must_use]
    pub const fn default_port(self) -> u16 {
        match self {
            Self::StartTls => 587,
            Self::ImplicitTls => 465,
            Self::Plaintext => 25,
        }
    }
}

/// SMTP `AUTH` username and redacted password.
#[derive(Clone, PartialEq, Eq)]
pub struct SmtpCredentials {
    username: String,
    password: String,
}

impl SmtpCredentials {
    /// Validate a non-empty username and password.
    pub fn try_new(username: &str, password: &str) -> Result<Self, NotifyError> {
        if username.trim().is_empty() || password.is_empty() {
            return Err(NotifyError::InvalidConfig(
                "SMTP username and password must be non-empty".to_string(),
            ));
        }
        Ok(Self {
            username: username.trim().to_string(),
            password: password.to_string(),
        })
    }

    /// Borrow the username.
    #[must_use]
    pub fn username(&self) -> &str {
        &self.username
    }
}

impl fmt::Debug for SmtpCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SmtpCredentials")
            .field("username", &self.username)
            .field("password", &"[REDACTED]")
            .finish()
    }
}

/// Configuration for [`SmtpTransport`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    pub security: SmtpSecurity,
    pub credentials: Option<SmtpCredentials>,
    pub timeout: Duration,
}

impl SmtpConfig {
    /// `STARTTLS` on port 587 without credentials and with a 10 second timeout.
    pub fn try_new(host: &str) -> Result<Self, NotifyError> {
        let host = host.trim();
        if host.is_empty() || host.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(NotifyError::InvalidConfig(
                "SMTP host must be non-empty without whitespace".to_string(),
            ));
        }
        Ok(Self {
            host: host.to_string(),
            port: SmtpSecurity::StartTls.default_port(),
            security: SmtpSecurity::StartTls,
            credentials: None,
            timeout: Duration::from_secs(10),
        })
    }

    /// Switch security mode and move to its conventional port; call [`Self::with_port`] after
    /// this to use another port.
    #[must_use]
    pub const fn with_security(mut self, security: SmtpSecurity) -> Self {
        self.security = security;
        self.port = security.default_port();
        self
    }

    /// Override the server port.
    #[must_use]
    pub const fn with_port(mut self, port: u16) -> Self {
        self.port = port;
        self
    }

    /// Authenticate with `AUTH` (TLS modes only).
    #[must_use]
    pub fn with_credentials(mut self, credentials: SmtpCredentials) -> Self {
        self.credentials = Some(credentials);
        self
    }

    /// Override the connection and command timeout.
    #[must_use]
    pub const fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
}

/// [`EmailTransport`] delivering through an SMTP relay; one connection per message.
#[derive(Clone)]
pub struct SmtpTransport {
    mailer: AsyncSmtpTransport<Tokio1Executor>,
}

impl SmtpTransport {
    /// Build the transport. No connection is opened until the first message is sent.
    pub fn try_new(config: SmtpConfig) -> Result<Self, NotifyError> {
        if config.security == SmtpSecurity::Plaintext && config.credentials.is_some() {
            return Err(NotifyError::InvalidConfig(
                "SMTP credentials require StartTls or ImplicitTls".to_string(),
            ));
        }
        relay_builder(&config).map(|builder| Self {
            mailer: finish_builder(builder, config),
        })
    }

    /// Hand a built message to the relay; a failed build is passed through unchanged.
    fn deliver<'a>(
        &'a self,
        email: Result<Message, NotifyError>,
    ) -> NotifyFuture<'a, Result<(), NotifyError>> {
        email.map_or_else(
            |err| {
                Box::pin(std::future::ready(Err(err))) as NotifyFuture<'a, Result<(), NotifyError>>
            },
            |msg| {
                Box::pin(async move {
                    self.mailer
                        .send(msg)
                        .await
                        .map(drop)
                        .map_err(transport_error)
                })
            },
        )
    }
}

impl fmt::Debug for SmtpTransport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SmtpTransport")
    }
}

impl EmailTransport for SmtpTransport {
    fn send_email<'a>(
        &'a self,
        message: &'a EmailMessage,
    ) -> NotifyFuture<'a, Result<(), NotifyError>> {
        self.deliver(build_message(message))
    }
}

fn relay_builder(config: &SmtpConfig) -> Result<AsyncSmtpTransportBuilder, NotifyError> {
    let host = config.host.as_str();
    match config.security {
        SmtpSecurity::StartTls => {
            AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(host).map_err(transport_error)
        }
        SmtpSecurity::ImplicitTls => {
            AsyncSmtpTransport::<Tokio1Executor>::relay(host).map_err(transport_error)
        }
        SmtpSecurity::Plaintext => Ok(AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(
            host,
        )),
    }
}

fn finish_builder(
    builder: AsyncSmtpTransportBuilder,
    config: SmtpConfig,
) -> AsyncSmtpTransport<Tokio1Executor> {
    let builder = builder.port(config.port).timeout(Some(config.timeout));
    match config.credentials {
        Some(credentials) => builder
            .credentials(Credentials::new(credentials.username, credentials.password))
            .build(),
        None => builder.build(),
    }
}

/// Convert a validated [`Mailbox`]; the address was already checked, so no re-validation.
fn lettre_mailbox(mailbox: &Mailbox) -> LettreMailbox {
    let address = mailbox.address();
    LettreMailbox::new(
        mailbox.name().map(str::to_string),
        Address::new_dangerous(address.local_part(), address.domain()),
    )
}

fn build_message(message: &EmailMessage) -> Result<Message, NotifyError> {
    let mut builder = Message::builder()
        .from(lettre_mailbox(message.from()))
        .subject(message.subject());
    for recipient in message.to() {
        builder = builder.to(lettre_mailbox(recipient));
    }
    if let Some(reply_to) = message.reply_to() {
        builder = builder.reply_to(lettre_mailbox(reply_to));
    }
    let built = match message.body() {
        EmailBody::Text(text) => builder.singlepart(SinglePart::plain(text.clone())),
        EmailBody::Html(html) => builder.singlepart(SinglePart::html(html.clone())),
        EmailBody::TextAndHtml { text, html } => builder.multipart(
            MultiPart::alternative_plain_html(text.clone(), html.clone()),
        ),
    };
    built.map_err(invalid_message)
}

fn invalid_message(err: lettre::error::Error) -> NotifyError {
    NotifyError::InvalidConfig(format!("invalid email message: {err}"))
}

/// 4xx replies, timeouts, and connection failures are retryable; 5xx replies, protocol, TLS
/// setup, and client-side errors are not.
fn transport_error(err: lettre::transport::smtp::Error) -> NotifyError {
    let retryable = !(err.is_permanent() || err.is_client() || err.is_tls() || err.is_response());
    NotifyError::Transport {
        channel: SMTP_CHANNEL.to_string(),
        message: err.to_string(),
        retryable,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    /// `EmailMessage` validation makes a failed `lettre` build unreachable from the public API,
    /// so the pass-through path is exercised directly.
    #[test]
    fn failed_builds_are_reported_without_connecting() {
        let missing_from = Message::builder().body(String::from("x")).unwrap_err();
        let err = invalid_message(missing_from);
        assert!(err
            .to_string()
            .starts_with("invalid notification configuration"));

        let transport = SmtpTransport::try_new(
            SmtpConfig::try_new("127.0.0.1")
                .unwrap()
                .with_security(SmtpSecurity::Plaintext)
                .with_port(9),
        )
        .unwrap();
        assert!(format!("{transport:?}").contains("SmtpTransport"));
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let result = rt.block_on(transport.deliver(Err(err)));
        assert!(format!("{result:?}").starts_with("Err(InvalidConfig("));
    }
}
