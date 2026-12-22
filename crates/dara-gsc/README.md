# dara-gsc

Typed async client for the Google Search Console API:

- **Search Analytics**: `query_search_analytics` with dimensions (including `hour`), dimension filter groups, search `type`, `dataState`, `aggregationType`, `rowLimit`, and `startRow`; `query_search_analytics_all` pages with `startRow` until a short page
- **URL Inspection**: `inspect_url` returns typed index status, mobile usability, and rich-results verdicts
- **Sitemaps**: `list_sitemaps`, `get_sitemap`, `submit_sitemap`, `delete_sitemap`, with Google's string-encoded counters parsed to `u64`
- **Sites**: `list_sites` with typed `PermissionLevel`
- **Errors**: Google error envelopes map to `GscError::Api { http_status, status, reason, message }`; status enums carry an `Unknown` variant so new API values never break decoding
- **Authentication**: service-account tokens via `dara-google-auth` (re-exported), cached and refreshed early

Reading needs `OAuthScope::webmasters_readonly()`; `submit_sitemap` and `delete_sitemap` need `OAuthScope::webmasters()`.
`GscClient::with_base_url` targets a local mock server in tests.

## Example

```rust,no_run
use dara_gsc::{
    Credentials, DataState, Dimension, DimensionFilter, DimensionFilterGroup, FilterOperator,
    GscClient, OAuthScope, SearchAnalyticsQuery, ServiceAccountKey, SiteUrl, UrlInspectionRequest,
};

#[tokio::main]
async fn main() -> Result<(), dara_gsc::GscError> {
    let key = ServiceAccountKey::from_file(std::path::Path::new("service-account.json"))?;
    let client = GscClient::new(Credentials::service_account(
        key,
        vec![OAuthScope::webmasters_readonly()],
    ))?;
    let site = SiteUrl::from("sc-domain:example.com");

    let query = SearchAnalyticsQuery::new("2026-11-01", "2026-11-28")
        .dimensions(&[Dimension::Query, Dimension::Page])
        .filter_group(DimensionFilterGroup::all_of(vec![DimensionFilter::new(
            Dimension::Country,
            FilterOperator::Equals,
            "est",
        )]))
        .data_state(DataState::All);
    for row in client.query_search_analytics_all(&site, &query).await? {
        println!("{:?}: {} clicks at position {:.1}", row.keys, row.clicks, row.position);
    }

    let request = UrlInspectionRequest::new(site.clone(), "https://example.com/").language_code("en");
    let inspection = client.inspect_url(&request).await?;
    println!("{:?}", inspection.index_status_result.and_then(|status| status.verdict));

    for sitemap in client.list_sitemaps(&site).await? {
        println!("{}: {} errors, {} warnings", sitemap.path, sitemap.errors, sitemap.warnings);
    }
    Ok(())
}
```
