//! Search Console properties (`sites.list`).

use std::fmt;

use serde::{Deserialize, Serialize};

const DOMAIN_PROPERTY_PREFIX: &str = "sc-domain:";

/// Search Console property: `sc-domain:example.com` or a URL prefix such as `https://example.com/`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SiteUrl(String);

impl SiteUrl {
    /// Borrow the property identifier.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// `true` for a Domain property (`sc-domain:`), `false` for a URL-prefix property.
    #[must_use]
    pub fn is_domain_property(&self) -> bool {
        self.0.starts_with(DOMAIN_PROPERTY_PREFIX)
    }
}

impl From<&str> for SiteUrl {
    fn from(site_url: &str) -> Self {
        Self(site_url.to_string())
    }
}

impl From<String> for SiteUrl {
    fn from(site_url: String) -> Self {
        Self(site_url)
    }
}

impl AsRef<str> for SiteUrl {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SiteUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Access level of the authenticated principal on a property.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PermissionLevel {
    SiteOwner,
    SiteFullUser,
    SiteRestrictedUser,
    /// Listed but not verified; most API calls for it fail.
    SiteUnverifiedUser,
    /// Missing, or a level this crate does not know yet.
    #[default]
    #[serde(other)]
    Unknown,
}

/// One property returned by `sites.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteEntry {
    pub site_url: SiteUrl,
    #[serde(default)]
    pub permission_level: PermissionLevel,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SitesListResponse {
    #[serde(default)]
    pub(crate) site_entry: Vec<SiteEntry>,
}
