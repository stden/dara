//! Submitted sitemaps (`sitemaps.list`, `sitemaps.get`).

use serde::{Deserialize, Deserializer, Serialize};

/// Format Google detected for a submitted feed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SitemapType {
    AtomFeed,
    NotSitemap,
    PatternSitemap,
    RssFeed,
    Sitemap,
    UrlList,
    /// A type this crate does not know yet.
    #[serde(other)]
    Unknown,
}

/// Sitemap metadata. Google sends the counters as JSON strings; they are parsed to `u64`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sitemap {
    /// Full sitemap URL.
    pub path: String,
    /// RFC 3339 time of the last submission.
    pub last_submitted: Option<String>,
    /// `true` while Google has not processed the latest submission.
    #[serde(default)]
    pub is_pending: bool,
    #[serde(default)]
    pub is_sitemaps_index: bool,
    #[serde(rename = "type")]
    pub sitemap_type: Option<SitemapType>,
    /// RFC 3339 time Google last downloaded the file.
    pub last_downloaded: Option<String>,
    #[serde(default, deserialize_with = "deserialize_count")]
    pub warnings: u64,
    #[serde(default, deserialize_with = "deserialize_count")]
    pub errors: u64,
    /// Submitted and indexed counts per content type.
    #[serde(default)]
    pub contents: Vec<SitemapContent>,
}

/// Counts for one content type (`web`, `image`, `video`, `news`, ...) in a sitemap.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SitemapContent {
    #[serde(default, rename = "type")]
    pub content_type: String,
    #[serde(default, deserialize_with = "deserialize_count")]
    pub submitted: u64,
    /// Deprecated by Google and usually `0`.
    #[serde(default, deserialize_with = "deserialize_count")]
    pub indexed: u64,
}

#[derive(Deserialize)]
pub(crate) struct SitemapsListResponse {
    #[serde(default)]
    pub(crate) sitemap: Vec<Sitemap>,
}

/// Accepts a count encoded as a JSON number, a decimal string, or `null` (zero).
fn deserialize_count<'de, D>(deserializer: D) -> Result<u64, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Count {
        Number(u64),
        Text(String),
    }

    match Option::<Count>::deserialize(deserializer)? {
        None => Ok(0),
        Some(Count::Number(count)) => Ok(count),
        Some(Count::Text(text)) => text.parse().map_err(serde::de::Error::custom),
    }
}
