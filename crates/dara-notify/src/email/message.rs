//! Typed, validated email message independent of any delivery backend.

use super::address::Mailbox;
use crate::message::NotifyError;

/// Most recipients one message may address (the common provider limit).
pub const MAX_RECIPIENTS: usize = 50;

/// Message body: plain text, HTML, or both as `multipart/alternative`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmailBody {
    Text(String),
    Html(String),
    TextAndHtml { text: String, html: String },
}

impl EmailBody {
    /// Plain-text part, if any.
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) | Self::TextAndHtml { text, .. } => Some(text),
            Self::Html(_) => None,
        }
    }

    /// HTML part, if any.
    #[must_use]
    pub fn html(&self) -> Option<&str> {
        match self {
            Self::Html(html) | Self::TextAndHtml { html, .. } => Some(html),
            Self::Text(_) => None,
        }
    }

    fn has_blank_part(&self) -> bool {
        [self.text(), self.html()]
            .into_iter()
            .flatten()
            .any(|part| part.trim().is_empty())
    }
}

/// Validated email ready for any [`super::EmailTransport`].
///
/// Rendering (templates, localisation, escaping user input into HTML) stays with the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmailMessage {
    from: Mailbox,
    to: Vec<Mailbox>,
    reply_to: Option<Mailbox>,
    subject: String,
    body: EmailBody,
}

impl EmailMessage {
    /// Validate recipients (1..=[`MAX_RECIPIENTS`]), a trimmed non-empty subject without control
    /// characters (no header injection), and non-blank body parts.
    pub fn try_new(
        from: Mailbox,
        to: Vec<Mailbox>,
        subject: &str,
        body: EmailBody,
    ) -> Result<Self, NotifyError> {
        validate_recipients(&to)?;
        let subject = subject.trim();
        if subject.is_empty() || subject.chars().any(char::is_control) {
            return Err(NotifyError::InvalidConfig(
                "email subject must be non-empty without control characters".to_string(),
            ));
        }
        if body.has_blank_part() {
            return Err(NotifyError::InvalidConfig(
                "email body parts must not be blank".to_string(),
            ));
        }
        Ok(Self::from_checked_parts(
            from,
            to,
            subject.to_string(),
            body,
        ))
    }

    /// Assemble parts the caller has already validated.
    pub(crate) fn from_checked_parts(
        from: Mailbox,
        to: Vec<Mailbox>,
        subject: String,
        body: EmailBody,
    ) -> Self {
        Self {
            from,
            to,
            reply_to: None,
            subject,
            body,
        }
    }

    /// Set the `Reply-To` mailbox.
    #[must_use]
    pub fn with_reply_to(mut self, reply_to: Mailbox) -> Self {
        self.reply_to = Some(reply_to);
        self
    }

    /// Sender mailbox.
    #[must_use]
    pub const fn from(&self) -> &Mailbox {
        &self.from
    }

    /// Recipient mailboxes.
    #[must_use]
    pub fn to(&self) -> &[Mailbox] {
        &self.to
    }

    /// `Reply-To` mailbox, if any.
    #[must_use]
    pub const fn reply_to(&self) -> Option<&Mailbox> {
        self.reply_to.as_ref()
    }

    /// Single-line subject.
    #[must_use]
    pub fn subject(&self) -> &str {
        &self.subject
    }

    /// Message body.
    #[must_use]
    pub const fn body(&self) -> &EmailBody {
        &self.body
    }

    /// Plain-text part, if any.
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        self.body.text()
    }

    /// HTML part, if any.
    #[must_use]
    pub fn html(&self) -> Option<&str> {
        self.body.html()
    }
}

/// Require between one and [`MAX_RECIPIENTS`] recipients.
pub(crate) fn validate_recipients(to: &[Mailbox]) -> Result<(), NotifyError> {
    if to.is_empty() || to.len() > MAX_RECIPIENTS {
        return Err(NotifyError::InvalidConfig(format!(
            "email needs 1..={MAX_RECIPIENTS} recipients, got {}",
            to.len()
        )));
    }
    Ok(())
}
