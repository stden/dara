//! URL Inspection (`urlInspection.index.inspect`).
//!
//! Every status enum carries an `Unknown` variant so that values Google adds
//! later deserialize instead of failing the whole response.

use serde::{Deserialize, Serialize};

use crate::sites::SiteUrl;

/// Request body for `urlInspection.index.inspect`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UrlInspectionRequest {
    /// Fully qualified URL inside `site_url`.
    pub inspection_url: String,
    pub site_url: SiteUrl,
    /// BCP-47 language for translated messages; Google defaults to `en-US`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language_code: Option<String>,
}

impl UrlInspectionRequest {
    /// Inspect `inspection_url` as seen by the `site_url` property.
    #[must_use]
    pub fn new(site_url: impl Into<SiteUrl>, inspection_url: impl Into<String>) -> Self {
        Self {
            inspection_url: inspection_url.into(),
            site_url: site_url.into(),
            language_code: None,
        }
    }

    /// Ask for messages in `language_code` (for example `et` or `en-US`).
    #[must_use]
    pub fn language_code(mut self, language_code: impl Into<String>) -> Self {
        self.language_code = Some(language_code.into());
        self
    }
}

/// Overall outcome of an inspection section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Verdict {
    #[serde(rename = "VERDICT_UNSPECIFIED")]
    Unspecified,
    Pass,
    Partial,
    Fail,
    Neutral,
    #[serde(other)]
    Unknown,
}

/// Whether `robots.txt` allows crawling the URL.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RobotsTxtState {
    #[serde(rename = "ROBOTS_TXT_STATE_UNSPECIFIED")]
    Unspecified,
    Allowed,
    Disallowed,
    #[serde(other)]
    Unknown,
}

/// Whether the page allows indexing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum IndexingState {
    #[serde(rename = "INDEXING_STATE_UNSPECIFIED")]
    Unspecified,
    IndexingAllowed,
    BlockedByMetaTag,
    BlockedByHttpHeader,
    BlockedByRobotsTxt,
    #[serde(other)]
    Unknown,
}

/// Result of Google's last fetch of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PageFetchState {
    #[serde(rename = "PAGE_FETCH_STATE_UNSPECIFIED")]
    Unspecified,
    Successful,
    #[serde(rename = "SOFT_404")]
    Soft404,
    BlockedRobotsTxt,
    NotFound,
    AccessDenied,
    ServerError,
    RedirectError,
    AccessForbidden,
    #[serde(rename = "BLOCKED_4XX")]
    Blocked4xx,
    InternalCrawlError,
    InvalidUrl,
    #[serde(other)]
    Unknown,
}

/// Crawler that fetched the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CrawlingUserAgent {
    #[serde(rename = "CRAWLING_USER_AGENT_UNSPECIFIED")]
    Unspecified,
    Desktop,
    Mobile,
    #[serde(other)]
    Unknown,
}

/// Severity of a reported issue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Severity {
    #[serde(rename = "SEVERITY_UNSPECIFIED")]
    Unspecified,
    Warning,
    Error,
    #[serde(other)]
    Unknown,
}

/// Index coverage and crawl details.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexStatusResult {
    pub verdict: Option<Verdict>,
    /// Human-readable state such as `Submitted and indexed`.
    pub coverage_state: Option<String>,
    pub robots_txt_state: Option<RobotsTxtState>,
    pub indexing_state: Option<IndexingState>,
    /// RFC 3339 time of the last crawl.
    pub last_crawl_time: Option<String>,
    pub page_fetch_state: Option<PageFetchState>,
    pub google_canonical: Option<String>,
    pub user_canonical: Option<String>,
    pub crawled_as: Option<CrawlingUserAgent>,
    /// Sitemaps that list this URL.
    #[serde(default)]
    pub sitemap: Vec<String>,
    /// Pages known to link to this URL.
    #[serde(default)]
    pub referring_urls: Vec<String>,
}

/// One mobile-usability problem.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileUsabilityIssue {
    pub issue_type: Option<String>,
    pub severity: Option<Severity>,
    pub message: Option<String>,
}

/// Mobile-usability verdict (Google may omit this section).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileUsabilityResult {
    pub verdict: Option<Verdict>,
    #[serde(default)]
    pub issues: Vec<MobileUsabilityIssue>,
}

/// One structured-data problem.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RichResultIssue {
    #[serde(default)]
    pub issue_message: String,
    pub severity: Option<Severity>,
}

/// One structured-data item and its problems.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RichResultItem {
    pub name: Option<String>,
    #[serde(default)]
    pub issues: Vec<RichResultIssue>,
}

/// Structured data of one rich-result type (`FAQ`, `Breadcrumbs`, `Product`, ...).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedRichResult {
    #[serde(default)]
    pub rich_result_type: String,
    #[serde(default)]
    pub items: Vec<RichResultItem>,
}

/// Rich-results verdict and detected structured data.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RichResultsResult {
    pub verdict: Option<Verdict>,
    #[serde(default)]
    pub detected_items: Vec<DetectedRichResult>,
}

/// Inspection findings; sections Google omits are `None`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectionResult {
    /// Link to the same report in the Search Console UI.
    pub inspection_result_link: Option<String>,
    pub index_status_result: Option<IndexStatusResult>,
    pub mobile_usability_result: Option<MobileUsabilityResult>,
    pub rich_results_result: Option<RichResultsResult>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct InspectUrlResponse {
    #[serde(default)]
    pub(crate) inspection_result: InspectionResult,
}
