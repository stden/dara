#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use dara_gsc::{
    CrawlingUserAgent, GscError, IndexingState, InspectionResult, PageFetchState, RobotsTxtState,
    Severity, UrlInspectionRequest, Verdict,
};
use serde_json::json;
use wiremock::{
    matchers::{body_json, header, method, path},
    Mock, MockServer, ResponseTemplate,
};

const INSPECT_PATH: &str = "/v1/urlInspection/index:inspect";

#[tokio::test]
async fn inspect_url_posts_request_and_parses_full_result() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(INSPECT_PATH))
        .and(header("authorization", common::bearer().as_str()))
        .and(body_json(json!({
            "inspectionUrl": "https://example.com/pricing",
            "siteUrl": "sc-domain:example.com",
            "languageCode": "et"
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "inspectionResult": {
                "inspectionResultLink": "https://search.google.com/search-console/inspect?id=synthetic",
                "indexStatusResult": {
                    "sitemap": ["https://example.com/sitemap.xml"],
                    "referringUrls": ["https://example.com/"],
                    "verdict": "PASS",
                    "coverageState": "Submitted and indexed",
                    "robotsTxtState": "ALLOWED",
                    "indexingState": "INDEXING_ALLOWED",
                    "lastCrawlTime": "2026-11-20T08:00:00Z",
                    "pageFetchState": "SUCCESSFUL",
                    "googleCanonical": "https://example.com/pricing",
                    "userCanonical": "https://example.com/pricing",
                    "crawledAs": "MOBILE"
                },
                "mobileUsabilityResult": {
                    "verdict": "FAIL",
                    "issues": [{ "issueType": "TEXT_TOO_SMALL", "severity": "ERROR", "message": "Text too small" }]
                },
                "richResultsResult": {
                    "verdict": "PARTIAL",
                    "detectedItems": [{
                        "richResultType": "FAQ",
                        "items": [{
                            "name": "Acme FAQ",
                            "issues": [{ "issueMessage": "Missing field \"name\"", "severity": "WARNING" }]
                        }]
                    }]
                }
            }
        })))
        .expect(1)
        .mount(&server)
        .await;

    let request = UrlInspectionRequest::new(common::site(), "https://example.com/pricing")
        .language_code("et");
    let result = common::client(&server).inspect_url(&request).await.unwrap();

    let index = result.index_status_result.unwrap();
    assert_eq!(index.verdict, Some(Verdict::Pass));
    assert_eq!(
        index.coverage_state.as_deref(),
        Some("Submitted and indexed")
    );
    assert_eq!(index.robots_txt_state, Some(RobotsTxtState::Allowed));
    assert_eq!(index.indexing_state, Some(IndexingState::IndexingAllowed));
    assert_eq!(index.page_fetch_state, Some(PageFetchState::Successful));
    assert_eq!(index.crawled_as, Some(CrawlingUserAgent::Mobile));
    assert_eq!(index.sitemap, ["https://example.com/sitemap.xml"]);
    assert_eq!(index.referring_urls, ["https://example.com/"]);
    assert_eq!(index.google_canonical, index.user_canonical);
    assert!(index.last_crawl_time.is_some() && result.inspection_result_link.is_some());

    let mobile = result.mobile_usability_result.unwrap();
    assert_eq!(mobile.verdict, Some(Verdict::Fail));
    assert_eq!(mobile.issues[0].severity, Some(Severity::Error));
    assert_eq!(
        mobile.issues[0].issue_type.as_deref(),
        Some("TEXT_TOO_SMALL")
    );
    assert_eq!(mobile.issues[0].message.as_deref(), Some("Text too small"));

    let rich = result.rich_results_result.unwrap();
    assert_eq!(rich.verdict, Some(Verdict::Partial));
    let item = &rich.detected_items[0];
    assert_eq!(item.rich_result_type, "FAQ");
    assert_eq!(item.items[0].name.as_deref(), Some("Acme FAQ"));
    assert_eq!(item.items[0].issues[0].severity, Some(Severity::Warning));
    assert!(item.items[0].issues[0]
        .issue_message
        .contains("Missing field"));
}

#[tokio::test]
async fn request_without_language_omits_it_and_missing_result_is_empty() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(INSPECT_PATH))
        .and(body_json(json!({
            "inspectionUrl": "https://example.com/",
            "siteUrl": "https://example.com/"
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .expect(1)
        .mount(&server)
        .await;

    let request = UrlInspectionRequest::new("https://example.com/", "https://example.com/");
    let result = common::client(&server).inspect_url(&request).await.unwrap();
    assert_eq!(result, InspectionResult::default());
}

#[tokio::test]
async fn url_outside_the_property_is_an_invalid_argument() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(INSPECT_PATH))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "error": {
                "code": 400,
                "message": "URL does not belong to the property.",
                "status": "INVALID_ARGUMENT"
            }
        })))
        .mount(&server)
        .await;

    let request = UrlInspectionRequest::new(common::site(), "https://example.org/");
    let err = common::client(&server)
        .inspect_url(&request)
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        GscError::Api { http_status: 400, ref status, .. } if status.as_deref() == Some("INVALID_ARGUMENT")
    ));
}

#[test]
fn inspection_enums_follow_api_names_and_tolerate_new_values() {
    let cases = [
        ("VERDICT_UNSPECIFIED", json!(Verdict::Unspecified)),
        ("NEUTRAL", json!(Verdict::Neutral)),
        (
            "ROBOTS_TXT_STATE_UNSPECIFIED",
            json!(RobotsTxtState::Unspecified),
        ),
        ("DISALLOWED", json!(RobotsTxtState::Disallowed)),
        (
            "INDEXING_STATE_UNSPECIFIED",
            json!(IndexingState::Unspecified),
        ),
        (
            "BLOCKED_BY_META_TAG",
            json!(IndexingState::BlockedByMetaTag),
        ),
        (
            "BLOCKED_BY_HTTP_HEADER",
            json!(IndexingState::BlockedByHttpHeader),
        ),
        (
            "BLOCKED_BY_ROBOTS_TXT",
            json!(IndexingState::BlockedByRobotsTxt),
        ),
        (
            "PAGE_FETCH_STATE_UNSPECIFIED",
            json!(PageFetchState::Unspecified),
        ),
        ("SOFT_404", json!(PageFetchState::Soft404)),
        (
            "BLOCKED_ROBOTS_TXT",
            json!(PageFetchState::BlockedRobotsTxt),
        ),
        ("NOT_FOUND", json!(PageFetchState::NotFound)),
        ("ACCESS_DENIED", json!(PageFetchState::AccessDenied)),
        ("SERVER_ERROR", json!(PageFetchState::ServerError)),
        ("REDIRECT_ERROR", json!(PageFetchState::RedirectError)),
        ("ACCESS_FORBIDDEN", json!(PageFetchState::AccessForbidden)),
        ("BLOCKED_4XX", json!(PageFetchState::Blocked4xx)),
        (
            "INTERNAL_CRAWL_ERROR",
            json!(PageFetchState::InternalCrawlError),
        ),
        ("INVALID_URL", json!(PageFetchState::InvalidUrl)),
        (
            "CRAWLING_USER_AGENT_UNSPECIFIED",
            json!(CrawlingUserAgent::Unspecified),
        ),
        ("DESKTOP", json!(CrawlingUserAgent::Desktop)),
        ("SEVERITY_UNSPECIFIED", json!(Severity::Unspecified)),
    ];
    for (wire, serialized) in cases {
        assert_eq!(serialized, json!(wire));
    }

    let soft_404: PageFetchState = serde_json::from_value(json!("SOFT_404")).unwrap();
    assert_eq!(soft_404, PageFetchState::Soft404);
    let future = json!("SOMETHING_NEW");
    assert_eq!(
        serde_json::from_value::<Verdict>(future.clone()).unwrap(),
        Verdict::Unknown
    );
    assert_eq!(
        serde_json::from_value::<RobotsTxtState>(future.clone()).unwrap(),
        RobotsTxtState::Unknown
    );
    assert_eq!(
        serde_json::from_value::<IndexingState>(future.clone()).unwrap(),
        IndexingState::Unknown
    );
    assert_eq!(
        serde_json::from_value::<PageFetchState>(future.clone()).unwrap(),
        PageFetchState::Unknown
    );
    assert_eq!(
        serde_json::from_value::<CrawlingUserAgent>(future.clone()).unwrap(),
        CrawlingUserAgent::Unknown
    );
    assert_eq!(
        serde_json::from_value::<Severity>(future).unwrap(),
        Severity::Unknown
    );
}
