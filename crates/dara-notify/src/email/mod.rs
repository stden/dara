//! Email channel: typed messages, a pluggable [`EmailTransport`], and [`EmailNotifier`].
//!
//! Backends: [`ResendTransport`] (feature `email-resend`) and [`SmtpTransport`]
//! (feature `email-smtp`). Templates stay outside this crate; build an [`EmailMessage`] from
//! already rendered text or HTML.

mod address;
mod message;
#[cfg(feature = "email-resend")]
mod resend;
#[cfg(feature = "email-smtp")]
mod smtp;

pub use address::{EmailAddress, Mailbox};
pub use message::{EmailBody, EmailMessage, MAX_RECIPIENTS};
#[cfg(feature = "email-resend")]
pub use resend::{ResendApiKey, ResendConfig, ResendTransport};
#[cfg(feature = "email-smtp")]
pub use smtp::{SmtpConfig, SmtpCredentials, SmtpSecurity, SmtpTransport};

use crate::message::{ChannelName, Notification, Notifier, NotifyError, NotifyFuture};

/// Delivery backend for [`EmailMessage`]s.
pub trait EmailTransport: Send + Sync {
    /// Deliver `message` to every recipient.
    fn send_email<'a>(
        &'a self,
        message: &'a EmailMessage,
    ) -> NotifyFuture<'a, Result<(), NotifyError>>;
}

/// [`Notifier`] that mails each [`Notification`] as plain text to fixed recipients.
pub struct EmailNotifier<T> {
    channel: ChannelName,
    transport: T,
    from: Mailbox,
    to: Vec<Mailbox>,
    reply_to: Option<Mailbox>,
}

impl<T: EmailTransport> EmailNotifier<T> {
    /// Construct a notifier sending from `from` to 1..=[`MAX_RECIPIENTS`] recipients.
    pub fn try_new(
        channel: ChannelName,
        transport: T,
        from: Mailbox,
        to: Vec<Mailbox>,
    ) -> Result<Self, NotifyError> {
        message::validate_recipients(&to)?;
        Ok(Self {
            channel,
            transport,
            from,
            to,
            reply_to: None,
        })
    }

    /// Set the `Reply-To` mailbox of every notification email.
    #[must_use]
    pub fn with_reply_to(mut self, reply_to: Mailbox) -> Self {
        self.reply_to = Some(reply_to);
        self
    }

    /// Borrow the underlying transport (for example to send transactional [`EmailMessage`]s).
    #[must_use]
    pub const fn transport(&self) -> &T {
        &self.transport
    }

    /// Render `msg` as `[severity] subject` with the body and `key: value` metadata lines.
    ///
    /// Control characters in the subject become spaces, and an empty body falls back to the
    /// subject line, so rendering never fails.
    #[must_use]
    pub fn render(&self, msg: &Notification) -> EmailMessage {
        let subject: String = format!("[{}] {}", msg.severity, msg.subject)
            .chars()
            .map(|ch| if ch.is_control() { ' ' } else { ch })
            .collect();
        let subject = subject.trim_end().to_string();
        let mut text = msg.body.trim().to_string();
        if !msg.metadata.is_empty() {
            text.push('\n');
            for (key, value) in &msg.metadata {
                text.push_str(&format!("\n{key}: {value}"));
            }
        }
        if text.trim().is_empty() {
            text.clone_from(&subject);
        }
        let email = EmailMessage::from_checked_parts(
            self.from.clone(),
            self.to.clone(),
            subject,
            EmailBody::Text(text),
        );
        match &self.reply_to {
            Some(reply_to) => email.with_reply_to(reply_to.clone()),
            None => email,
        }
    }
}

impl<T: EmailTransport> Notifier for EmailNotifier<T> {
    fn channel(&self) -> &ChannelName {
        &self.channel
    }

    fn send<'a>(&'a self, msg: &'a Notification) -> NotifyFuture<'a, Result<(), NotifyError>> {
        Box::pin(async move {
            let email = self.render(msg);
            self.transport.send_email(&email).await
        })
    }
}
