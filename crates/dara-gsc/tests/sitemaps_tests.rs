#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use dara_gsc::{GscError, SitemapType};
use serde_json::json;
use wiremock::{
    matchers::{header, method, path},
    Mock, MockServer, ResponseTemplate,
};

const FEED: &str = "https://example.com/sitemap.xml";
const FEED_SEGMENT: &str = "https%3A%2F%2Fexample.com%2Fsitemap.xml";

fn sitemaps_path() -> String {
    format!("/webmasters/v3/sites/{}/sitemaps", common::DOMAIN_SEGMENT)
}

fn feed_path() -> String {
    format!("{}/{FEED_SEGMENT}", sitemaps_path())
}

fn sitemap_json() -> serde_json::Value {
    json!({
        "path": FEED,
        "lastSubmitted": "2026-11-01T10:00:00Z",
        "isPending": false,
        "isSitemapsIndex": true,
        "type": "sitemap",
        "lastDownloaded": "2026-11-02T10:00:00Z",
        "warnings": "2",
        "errors": 1,
        "contents": [{ "type": "web", "submitted": "120", "indexed": null }]
    })
}

#[tokio::test]
async fn list_sitemaps_parses_string_and_numeric_counts() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(sitemaps_path()))
        .and(header("authorization", common::bearer().as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "sitemap": [sitemap_json(), { "path": "https://example.com/feed.rss", "type": "rssFeed", "isPending": true }]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let sitemaps = common::client(&server)
        .list_sitemaps(&common::site())
        .await
        .unwrap();
    assert_eq!(sitemaps.len(), 2);
    let index = &sitemaps[0];
    assert_eq!(index.path, FEED);
    assert!(index.is_sitemaps_index && !index.is_pending);
    assert_eq!(index.sitemap_type, Some(SitemapType::Sitemap));
    assert_eq!((index.warnings, index.errors), (2, 1));
    assert_eq!(index.contents[0].content_type, "web");
    assert_eq!(
        (index.contents[0].submitted, index.contents[0].indexed),
        (120, 0)
    );
    assert!(index.last_submitted.is_some() && index.last_downloaded.is_some());

    let feed = &sitemaps[1];
    assert!(feed.is_pending);
    assert_eq!(feed.sitemap_type, Some(SitemapType::RssFeed));
    assert_eq!((feed.warnings, feed.errors), (0, 0));
    assert!(feed.contents.is_empty());
}

#[tokio::test]
async fn list_sitemaps_handles_properties_without_sitemaps() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(sitemaps_path()))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .mount(&server)
        .await;
    let sitemaps = common::client(&server)
        .list_sitemaps(&common::site())
        .await
        .unwrap();
    assert!(sitemaps.is_empty());
}

#[tokio::test]
async fn list_sitemaps_reports_missing_permission() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(sitemaps_path()))
        .respond_with(ResponseTemplate::new(403).set_body_json(json!({
            "error": { "code": 403, "message": "Forbidden", "status": "PERMISSION_DENIED" }
        })))
        .mount(&server)
        .await;
    let err = common::client(&server)
        .list_sitemaps(&common::site())
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        GscError::Api {
            http_status: 403,
            ..
        }
    ));
}

#[tokio::test]
async fn get_sitemap_encodes_the_feed_path() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(feed_path()))
        .respond_with(ResponseTemplate::new(200).set_body_json(sitemap_json()))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path(format!(
            "{}/https%3A%2F%2Fexample.com%2Fsite%20map.xml",
            sitemaps_path()
        )))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({ "path": "https://example.com/site map.xml", "type": "urlList" }),
        ))
        .expect(1)
        .mount(&server)
        .await;

    let client = common::client(&server);
    let sitemap = client.get_sitemap(&common::site(), FEED).await.unwrap();
    assert_eq!(sitemap.path, FEED);
    let spaced = client
        .get_sitemap(&common::site(), "https://example.com/site map.xml")
        .await
        .unwrap();
    assert_eq!(spaced.sitemap_type, Some(SitemapType::UrlList));
}

#[tokio::test]
async fn submit_and_delete_send_empty_requests() {
    let server = MockServer::start().await;
    Mock::given(method("PUT"))
        .and(path(feed_path()))
        .and(header("content-length", "0"))
        .and(header("authorization", common::bearer().as_str()))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(path(feed_path()))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;

    let client = common::client(&server);
    client.submit_sitemap(&common::site(), FEED).await.unwrap();
    client.delete_sitemap(&common::site(), FEED).await.unwrap();
}

#[tokio::test]
async fn malformed_counts_are_decode_errors() {
    for bad_count in [json!("many"), json!(true)] {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path(feed_path()))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({ "path": FEED, "warnings": bad_count })),
            )
            .mount(&server)
            .await;
        let err = common::client(&server)
            .get_sitemap(&common::site(), FEED)
            .await
            .unwrap_err();
        assert!(matches!(err, GscError::Decode(_)));
    }
}

#[test]
fn sitemap_types_follow_api_names() {
    let cases = [
        ("atomFeed", SitemapType::AtomFeed),
        ("notSitemap", SitemapType::NotSitemap),
        ("patternSitemap", SitemapType::PatternSitemap),
        ("somethingNew", SitemapType::Unknown),
    ];
    for (wire, expected) in cases {
        assert_eq!(
            serde_json::from_value::<SitemapType>(json!(wire)).unwrap(),
            expected
        );
    }
}
