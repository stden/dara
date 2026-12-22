//! Validated email addresses and display-name mailboxes.

use std::{fmt, str::FromStr};

use crate::message::NotifyError;

const MAX_ADDRESS_LEN: usize = 254;
const MAX_LOCAL_LEN: usize = 64;
const MAX_DOMAIN_LEN: usize = 253;
const MAX_LABEL_LEN: usize = 63;

/// RFC 5322 `atext` punctuation allowed in a dot-atom local part.
const ATEXT_PUNCTUATION: &str = "!#$%&'*+-/=?^_`{|}~";

/// ASCII `local@domain` address with a dot-atom local part and a DNS domain.
///
/// Quoted local parts, address literals (`[192.0.2.1]`), and non-ASCII text are rejected;
/// encode internationalized domains as punycode (`xn--`) first. The domain needs at least two
/// labels and a non-numeric top-level label.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct EmailAddress(String);

impl EmailAddress {
    /// Validate and wrap a trimmed address.
    pub fn try_new(raw: &str) -> Result<Self, NotifyError> {
        let trimmed = raw.trim();
        let valid = trimmed.len() <= MAX_ADDRESS_LEN
            && trimmed
                .split_once('@')
                .is_some_and(|(local, domain)| is_local_part(local) && is_domain(domain));
        if !valid {
            return Err(NotifyError::InvalidConfig(format!(
                "invalid email address '{trimmed}'"
            )));
        }
        Ok(Self(trimmed.to_string()))
    }

    /// Borrow the full address.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Part before `@`.
    #[must_use]
    pub fn local_part(&self) -> &str {
        self.parts().0
    }

    /// Part after `@`.
    #[must_use]
    pub fn domain(&self) -> &str {
        self.parts().1
    }

    fn parts(&self) -> (&str, &str) {
        self.0.split_once('@').unwrap_or_default()
    }
}

impl fmt::Display for EmailAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

fn is_atext(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ATEXT_PUNCTUATION.contains(ch)
}

fn is_local_part(local: &str) -> bool {
    local.len() <= MAX_LOCAL_LEN
        && local
            .split('.')
            .all(|atom| !atom.is_empty() && atom.chars().all(is_atext))
}

fn is_domain(domain: &str) -> bool {
    let labels: Vec<&str> = domain.split('.').collect();
    let top_level_is_numeric = labels
        .last()
        .is_some_and(|label| label.chars().all(|ch| ch.is_ascii_digit()));
    domain.len() <= MAX_DOMAIN_LEN
        && labels.len() >= 2
        && !top_level_is_numeric
        && labels.iter().all(|label| is_dns_label(label))
}

fn is_dns_label(label: &str) -> bool {
    (1..=MAX_LABEL_LEN).contains(&label.len())
        && !label.starts_with('-')
        && !label.ends_with('-')
        && label
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
}

/// Email address with an optional display name, such as `Acme Support <support@example.com>`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Mailbox {
    name: Option<String>,
    address: EmailAddress,
}

impl Mailbox {
    /// Mailbox without a display name.
    #[must_use]
    pub const fn new(address: EmailAddress) -> Self {
        Self {
            name: None,
            address,
        }
    }

    /// Attach a trimmed, non-empty display name without control characters.
    pub fn with_name(mut self, name: &str) -> Result<Self, NotifyError> {
        let trimmed = name.trim();
        if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
            return Err(NotifyError::InvalidConfig(
                "mailbox display name must be non-empty without control characters".to_string(),
            ));
        }
        self.name = Some(trimmed.to_string());
        Ok(self)
    }

    /// Display name, if any.
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Borrow the address.
    #[must_use]
    pub const fn address(&self) -> &EmailAddress {
        &self.address
    }
}

/// Parses `address`, `<address>`, `Name <address>`, or `"Quoted, Name" <address>`.
impl FromStr for Mailbox {
    type Err = NotifyError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let trimmed = raw.trim();
        let Some((name, address)) = trimmed
            .strip_suffix('>')
            .and_then(|rest| rest.rsplit_once('<'))
        else {
            return EmailAddress::try_new(trimmed).map(Self::new);
        };
        let mailbox = Self::new(EmailAddress::try_new(address)?);
        let name = unquote(name.trim());
        if name.is_empty() {
            return Ok(mailbox);
        }
        mailbox.with_name(&name)
    }
}

/// Formats as RFC 5322 `name-addr`, quoting the display name when it holds special characters.
impl fmt::Display for Mailbox {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.name {
            None => write!(f, "{}", self.address),
            Some(name) if name.chars().all(|ch| ch == ' ' || is_atext(ch)) => {
                write!(f, "{name} <{}>", self.address)
            }
            Some(name) => {
                let escaped = name.replace('\\', "\\\\").replace('"', "\\\"");
                write!(f, "\"{escaped}\" <{}>", self.address)
            }
        }
    }
}

/// Strip one pair of surrounding double quotes and undo backslash escapes inside them.
fn unquote(name: &str) -> String {
    let Some(inner) = name
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    else {
        return name.to_string();
    };
    let mut out = String::with_capacity(inner.len());
    let mut escaped = false;
    for ch in inner.chars() {
        if ch == '\\' && !escaped {
            escaped = true;
            continue;
        }
        escaped = false;
        out.push(ch);
    }
    out
}
