//! Async Search Console HTTP client.

use std::time::Duration;

use dara_google_auth::{Credentials, TokenProvider};
use reqwest::{header::CONTENT_LENGTH, RequestBuilder, Response};
use serde::de::DeserializeOwned;

use crate::{
    analytics::{SearchAnalyticsQuery, SearchAnalyticsResponse, SearchAnalyticsRow, MAX_ROW_LIMIT},
    error::GscError,
    inspection::{InspectUrlResponse, InspectionResult, UrlInspectionRequest},
    sitemaps::{Sitemap, SitemapsListResponse},
    sites::{SiteEntry, SiteUrl, SitesListResponse},
};

/// Production root serving both the Webmasters v3 and the URL Inspection v1 paths.
pub const DEFAULT_SEARCH_CONSOLE_BASE_URL: &str = "https://searchconsole.googleapis.com";

const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const WEBMASTERS_PATH: &str = "webmasters/v3";
const INSPECT_PATH: &str = "v1/urlInspection/index:inspect";

/// Async Google Search Console API client. Clones share the HTTP pool and token cache.
#[derive(Debug, Clone)]
pub struct GscClient {
    http: reqwest::Client,
    base_url: String,
    tokens: TokenProvider,
}

impl GscClient {
    /// Client for [`DEFAULT_SEARCH_CONSOLE_BASE_URL`].
    pub fn new(credentials: Credentials) -> Result<Self, GscError> {
        Self::with_base_url(credentials, DEFAULT_SEARCH_CONSOLE_BASE_URL)
    }

    /// Client for another API root, such as a local mock server.
    pub fn with_base_url(
        credentials: Credentials,
        base_url: impl Into<String>,
    ) -> Result<Self, GscError> {
        Self::with_base_url_inner(credentials, base_url.into())
    }

    fn with_base_url_inner(credentials: Credentials, base_url: String) -> Result<Self, GscError> {
        let base_url = base_url.trim_end_matches('/').to_string();
        reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .build()
            .map(|http| Self {
                tokens: TokenProvider::new(credentials, http.clone()),
                http,
                base_url,
            })
            .map_err(GscError::from)
    }

    /// List the properties visible to the caller (`sites.list`).
    pub async fn list_sites(&self) -> Result<Vec<SiteEntry>, GscError> {
        let url = format!("{}/{WEBMASTERS_PATH}/sites", self.base_url);
        let response: SitesListResponse = self.send_json(self.http.get(url)).await?;
        Ok(response.site_entry)
    }

    /// Run one `searchAnalytics.query` request.
    pub async fn query_search_analytics(
        &self,
        site: &SiteUrl,
        query: &SearchAnalyticsQuery,
    ) -> Result<SearchAnalyticsResponse, GscError> {
        let url = self.site_url(site, "/searchAnalytics/query");
        self.send_json(self.http.post(url).json(query)).await
    }

    /// Run `query` page by page and return every row.
    ///
    /// Pages hold `query.row_limit` rows ([`MAX_ROW_LIMIT`] when unset) and start at
    /// `query.start_row` (zero when unset). Paging stops at the first short page.
    pub async fn query_search_analytics_all(
        &self,
        site: &SiteUrl,
        query: &SearchAnalyticsQuery,
    ) -> Result<Vec<SearchAnalyticsRow>, GscError> {
        let page_size = query.row_limit.unwrap_or(MAX_ROW_LIMIT).max(1);
        let mut page_query = query.clone().row_limit(page_size);
        let mut start_row = query.start_row.unwrap_or(0);
        let mut rows = Vec::new();
        loop {
            page_query.start_row = Some(start_row);
            let page = self.query_search_analytics(site, &page_query).await?.rows;
            let fetched = page.len();
            rows.extend(page);
            if fetched < page_size as usize {
                return Ok(rows);
            }
            start_row = start_row.saturating_add(page_size);
        }
    }

    /// Inspect one URL (`urlInspection.index.inspect`).
    pub async fn inspect_url(
        &self,
        request: &UrlInspectionRequest,
    ) -> Result<InspectionResult, GscError> {
        let url = format!("{}/{INSPECT_PATH}", self.base_url);
        let response: InspectUrlResponse =
            self.send_json(self.http.post(url).json(request)).await?;
        Ok(response.inspection_result)
    }

    /// List the sitemaps submitted for `site` (`sitemaps.list`).
    pub async fn list_sitemaps(&self, site: &SiteUrl) -> Result<Vec<Sitemap>, GscError> {
        let url = self.site_url(site, "/sitemaps");
        let response: SitemapsListResponse = self.send_json(self.http.get(url)).await?;
        Ok(response.sitemap)
    }

    /// Fetch one sitemap by its full URL (`sitemaps.get`).
    pub async fn get_sitemap(&self, site: &SiteUrl, feedpath: &str) -> Result<Sitemap, GscError> {
        self.send_json(self.http.get(self.sitemap_url(site, feedpath)))
            .await
    }

    /// Submit or resubmit a sitemap (`sitemaps.submit`); needs the read/write scope.
    pub async fn submit_sitemap(&self, site: &SiteUrl, feedpath: &str) -> Result<(), GscError> {
        let request = self
            .http
            .put(self.sitemap_url(site, feedpath))
            .header(CONTENT_LENGTH, 0);
        self.send(request).await.map(drop)
    }

    /// Remove a sitemap from Search Console (`sitemaps.delete`); needs the read/write scope.
    pub async fn delete_sitemap(&self, site: &SiteUrl, feedpath: &str) -> Result<(), GscError> {
        self.send(self.http.delete(self.sitemap_url(site, feedpath)))
            .await
            .map(drop)
    }

    fn site_url(&self, site: &SiteUrl, suffix: &str) -> String {
        format!(
            "{}/{WEBMASTERS_PATH}/sites/{}{suffix}",
            self.base_url,
            encode_path_segment(site.as_str())
        )
    }

    fn sitemap_url(&self, site: &SiteUrl, feedpath: &str) -> String {
        self.site_url(
            site,
            &format!("/sitemaps/{}", encode_path_segment(feedpath)),
        )
    }

    async fn send(&self, request: RequestBuilder) -> Result<Response, GscError> {
        let token = self.tokens.access_token().await?;
        let response = request.bearer_auth(token.as_str()).send().await?;
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        let body = response.text().await.unwrap_or_default();
        Err(GscError::from_api_body(status.as_u16(), &body))
    }

    async fn send_json<T: DeserializeOwned>(&self, request: RequestBuilder) -> Result<T, GscError> {
        let body = self.send(request).await?.text().await.unwrap_or_default();
        serde_json::from_str(&body).map_err(GscError::from)
    }
}

/// Percent-encode one path segment so `/` and `:` in site and feed URLs stay inside it.
///
/// Mirrors the private helper in `dara-gsheets`; move it to `dara-http-client`
/// once a third client needs it.
fn encode_path_segment(raw: &str) -> String {
    url::form_urlencoded::byte_serialize(raw.as_bytes())
        .map(|chunk| if chunk == "+" { "%20" } else { chunk })
        .collect()
}
