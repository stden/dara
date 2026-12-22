//! SSRF-safe outbound fetching of user-supplied URLs.
//!
//! Every hop of a [`fetch`] is checked before any byte leaves the process:
//!
//! 1. the URL must be absolute `http`/`https`, without credentials, on port 80 or
//!    443, and its host must not be local, internal, single-label, or a non-public
//!    IP literal ([`validate_url`], [`is_blocked_hostname`], [`is_public_ip`]);
//! 2. the hostname is resolved once and **every** returned address must be public
//!    ([`resolve_public`]);
//! 3. the connection is pinned to exactly those vetted addresses, so a second DNS
//!    answer cannot redirect it (DNS rebinding), and environment proxies are ignored;
//! 4. redirects are followed manually, re-running steps 1–3 for each `Location`,
//!    and credentials are dropped when the origin changes;
//! 5. the body is capped at [`Limits::max_bytes`] and the whole exchange at
//!    [`Limits::timeout`].
//!
//! [`AddressPolicy::PublicOnly`] is the default. [`AddressPolicy::AllowLoopback`]
//! exists for tests and local tooling only.
//!
//! ```no_run
//! use dara_http_client::safe::{fetch_public, Limits};
//!
//! # async fn run() -> Result<(), dara_http_client::safe::SafeFetchError> {
//! let page = fetch_public("https://example.com/", &Limits::default()).await?;
//! println!("{} {} bytes from {}", page.status, page.body.len(), page.final_url);
//! # Ok(())
//! # }
//! ```

mod fetch;
mod ip;
mod resolve;
mod target;

use std::{io, net::IpAddr, time::Duration};

use bytes::Bytes;
use http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use thiserror::Error;
use url::Url;

use crate::{HttpClientError, DEFAULT_USER_AGENT};

pub use fetch::{fetch, fetch_public};
pub use ip::is_public_ip;
pub use resolve::resolve_public;
pub use target::{
    is_blocked_hostname, validate_public_url, validate_url, UnsafeUrlError, MAX_URL_LEN,
};

/// Which destination addresses a fetch may reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum AddressPolicy {
    /// Production default: public addresses only, on ports 80 and 443.
    #[default]
    PublicOnly,
    /// **Tests and local tooling only.** Also admits loopback addresses
    /// (`127.0.0.0/8`, `::1`), `localhost` and `*.localhost` names, and any port.
    /// Private, link-local, and other non-public addresses stay blocked.
    AllowLoopback,
}

impl AddressPolicy {
    fn allows_loopback(self) -> bool {
        self == Self::AllowLoopback
    }

    fn allows_ip(self, ip: IpAddr) -> bool {
        is_public_ip(ip) || (self.allows_loopback() && ip.to_canonical().is_loopback())
    }

    fn allows_port(self, port: u16) -> bool {
        self.allows_loopback() || matches!(port, 80 | 443)
    }
}

/// What to do with a body larger than [`Limits::max_bytes`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Oversize {
    /// Fail with [`HttpClientError::ResponseTooLarge`].
    #[default]
    Reject,
    /// Keep the first `max_bytes` and set [`Fetched::truncated`].
    Truncate,
}

/// Resource limits for one [`fetch`], redirects included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Largest body kept, in bytes.
    pub max_bytes: usize,
    /// Handling of bodies above `max_bytes`.
    pub oversize: Oversize,
    /// Redirects followed before failing with [`SafeFetchError::TooManyRedirects`].
    pub max_redirects: usize,
    /// Deadline for the whole exchange: DNS, every hop, and the body.
    pub timeout: Duration,
    /// Deadline for each TCP/TLS connection.
    pub connect_timeout: Duration,
}

impl Default for Limits {
    /// 2 MiB body (rejected above), 5 redirects, 15 s overall, 5 s per connection.
    fn default() -> Self {
        Self {
            max_bytes: 2 * 1024 * 1024,
            oversize: Oversize::Reject,
            max_redirects: 5,
            timeout: Duration::from_secs(15),
            connect_timeout: Duration::from_secs(5),
        }
    }
}

/// HTTP methods a safe fetch may use; both are safe to repeat across redirects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchMethod {
    /// `GET`.
    Get,
    /// `HEAD`.
    Head,
}

/// A request for [`fetch`].
#[derive(Debug, Clone)]
pub struct FetchRequest {
    /// User-supplied URL, validated by [`validate_url`] before use.
    pub url: String,
    /// Request method.
    pub method: FetchMethod,
    /// Extra request headers. `Authorization`, `Cookie`, and
    /// `Proxy-Authorization` are dropped when a redirect changes origin.
    pub headers: HeaderMap,
    /// `User-Agent` sent on every hop.
    pub user_agent: String,
    /// Destination policy applied to the URL and every redirect.
    pub policy: AddressPolicy,
}

impl FetchRequest {
    /// `GET url` under [`AddressPolicy::PublicOnly`].
    #[must_use]
    pub fn get(url: impl Into<String>) -> Self {
        Self::new(url.into(), FetchMethod::Get)
    }

    /// `HEAD url` under [`AddressPolicy::PublicOnly`].
    #[must_use]
    pub fn head(url: impl Into<String>) -> Self {
        Self::new(url.into(), FetchMethod::Head)
    }

    fn new(url: String, method: FetchMethod) -> Self {
        Self {
            url,
            method,
            headers: HeaderMap::new(),
            user_agent: DEFAULT_USER_AGENT.to_string(),
            policy: AddressPolicy::PublicOnly,
        }
    }

    /// Add or replace a request header.
    #[must_use]
    pub fn with_header(mut self, name: HeaderName, value: HeaderValue) -> Self {
        self.headers.insert(name, value);
        self
    }

    /// Override the `User-Agent`.
    #[must_use]
    pub fn with_user_agent(mut self, user_agent: impl Into<String>) -> Self {
        self.user_agent = user_agent.into();
        self
    }

    /// Override the [`AddressPolicy`].
    #[must_use]
    pub fn with_policy(mut self, policy: AddressPolicy) -> Self {
        self.policy = policy;
        self
    }
}

/// One followed redirect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedirectHop {
    /// URL that answered with a redirect.
    pub from: Url,
    /// Redirect status (`301`, `302`, `303`, `307`, or `308`).
    pub status: StatusCode,
    /// Validated `Location` target.
    pub to: Url,
}

/// Final response of a [`fetch`].
#[derive(Debug, Clone)]
pub struct Fetched {
    /// Status of the final response.
    pub status: StatusCode,
    /// Headers of the final response.
    pub headers: HeaderMap,
    /// Body, at most [`Limits::max_bytes`] long.
    pub body: Bytes,
    /// `true` when the body was cut at [`Limits::max_bytes`] ([`Oversize::Truncate`]).
    pub truncated: bool,
    /// URL of the final response.
    pub final_url: Url,
    /// Redirects followed, in order.
    pub redirect_chain: Vec<RedirectHop>,
    /// Time from the start until the final response headers arrived.
    pub time_to_headers: Duration,
    /// Time from the start until the body was read.
    pub elapsed: Duration,
}

/// Errors returned by [`fetch`] and [`resolve_public`].
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum SafeFetchError {
    /// The URL, a redirect target, or a resolved address is not allowed.
    #[error(transparent)]
    Unsafe(#[from] UnsafeUrlError),
    /// The DNS lookup failed.
    #[error("DNS lookup for `{host}` failed: {source}")]
    Dns {
        host: String,
        #[source]
        source: io::Error,
    },
    /// The DNS lookup returned no addresses.
    #[error("DNS lookup for `{0}` returned no addresses")]
    NoAddresses(String),
    /// A redirect carried a `Location` that is not a valid URL.
    #[error("redirect Location header is not a valid URL")]
    InvalidRedirect,
    /// More than [`Limits::max_redirects`] redirects.
    #[error("more than {0} redirects")]
    TooManyRedirects(usize),
    /// [`Limits::timeout`] elapsed.
    #[error("request did not complete within {0:?}")]
    Timeout(Duration),
    /// Client construction, connection, transport, or body size failure.
    #[error(transparent)]
    Http(#[from] HttpClientError),
}
