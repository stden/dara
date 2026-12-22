#![forbid(unsafe_code)]
//! Typed async client for the Google Search Console API.
//!
//! - Search Analytics: [`GscClient::query_search_analytics`] and the paging helper
//!   [`GscClient::query_search_analytics_all`].
//! - URL Inspection: [`GscClient::inspect_url`].
//! - Sitemaps: list, get, submit, and delete.
//! - Sites: [`GscClient::list_sites`].
//!
//! Authentication comes from `dara-google-auth`; its [`Credentials`],
//! [`ServiceAccountKey`], and scope helpers are re-exported here.
//!
//! # Example
//!
//! ```no_run
//! use std::path::Path;
//!
//! use dara_gsc::{
//!     Credentials, Dimension, GscClient, OAuthScope, SearchAnalyticsQuery, ServiceAccountKey,
//!     SiteUrl, UrlInspectionRequest,
//! };
//!
//! # async fn run() -> Result<(), dara_gsc::GscError> {
//! let key = ServiceAccountKey::from_file(Path::new("service-account.json"))?;
//! let client = GscClient::new(Credentials::service_account(
//!     key,
//!     vec![OAuthScope::webmasters_readonly()],
//! ))?;
//!
//! let site = SiteUrl::from("sc-domain:example.com");
//! let query = SearchAnalyticsQuery::new("2026-11-01", "2026-11-28")
//!     .dimensions(&[Dimension::Query])
//!     .row_limit(1000);
//! let rows = client.query_search_analytics_all(&site, &query).await?;
//!
//! let request = UrlInspectionRequest::new(site, "https://example.com/");
//! let inspection = client.inspect_url(&request).await?;
//! assert!(rows.len() < 1_000_000 && inspection.inspection_result_link.is_some());
//! # Ok(())
//! # }
//! ```

mod analytics;
mod client;
mod error;
mod inspection;
mod sitemaps;
mod sites;

pub use analytics::{
    AggregationType, DataState, Dimension, DimensionFilter, DimensionFilterGroup, FilterOperator,
    GroupType, SearchAnalyticsMetadata, SearchAnalyticsQuery, SearchAnalyticsResponse,
    SearchAnalyticsRow, SearchType, MAX_ROW_LIMIT,
};
pub use client::{GscClient, DEFAULT_SEARCH_CONSOLE_BASE_URL};
pub use dara_google_auth::{
    AccessToken, AssertionKey, Credentials, GoogleAuthError, OAuthScope, ServiceAccountKey,
    WEBMASTERS_READONLY_SCOPE, WEBMASTERS_SCOPE,
};
pub use error::GscError;
pub use inspection::{
    CrawlingUserAgent, DetectedRichResult, IndexStatusResult, IndexingState, InspectionResult,
    MobileUsabilityIssue, MobileUsabilityResult, PageFetchState, RichResultIssue, RichResultItem,
    RichResultsResult, RobotsTxtState, Severity, UrlInspectionRequest, Verdict,
};
pub use sitemaps::{Sitemap, SitemapContent, SitemapType};
pub use sites::{PermissionLevel, SiteEntry, SiteUrl};
