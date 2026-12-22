#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use dara_gsc::{PermissionLevel, SiteEntry, SiteUrl};
use serde_json::json;
use wiremock::{
    matchers::{header, method, path},
    Mock, MockServer, ResponseTemplate,
};

#[tokio::test]
async fn list_sites_returns_typed_entries() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/webmasters/v3/sites"))
        .and(header("authorization", common::bearer().as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "siteEntry": [
                { "siteUrl": "sc-domain:example.com", "permissionLevel": "siteOwner" },
                { "siteUrl": "https://example.org/", "permissionLevel": "siteFullUser" },
                { "siteUrl": "https://shop.example.org/", "permissionLevel": "siteRestrictedUser" },
                { "siteUrl": "https://old.example.org/", "permissionLevel": "siteUnverifiedUser" },
                { "siteUrl": "https://new.example.org/", "permissionLevel": "siteFutureLevel" },
                { "siteUrl": "https://bare.example.org/" }
            ]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let sites = common::client(&server).list_sites().await.unwrap();
    let levels: Vec<PermissionLevel> = sites.iter().map(|s| s.permission_level).collect();
    assert_eq!(
        levels,
        [
            PermissionLevel::SiteOwner,
            PermissionLevel::SiteFullUser,
            PermissionLevel::SiteRestrictedUser,
            PermissionLevel::SiteUnverifiedUser,
            PermissionLevel::Unknown,
            PermissionLevel::Unknown,
        ]
    );
    assert_eq!(
        sites[0],
        SiteEntry {
            site_url: SiteUrl::from("sc-domain:example.com"),
            permission_level: PermissionLevel::SiteOwner,
        }
    );
}

#[tokio::test]
async fn list_sites_handles_accounts_without_properties() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/webmasters/v3/sites"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .mount(&server)
        .await;
    assert!(common::client(&server)
        .list_sites()
        .await
        .unwrap()
        .is_empty());
}

#[test]
fn site_url_conversions_and_property_kind() {
    let domain = SiteUrl::from("sc-domain:example.com".to_string());
    assert_eq!(domain.as_str(), "sc-domain:example.com");
    assert_eq!(domain.as_ref(), "sc-domain:example.com");
    assert_eq!(domain.to_string(), "sc-domain:example.com");
    assert!(domain.is_domain_property());
    assert!(!SiteUrl::from("https://example.com/").is_domain_property());
    assert_eq!(
        serde_json::to_value(&domain).unwrap(),
        json!("sc-domain:example.com")
    );
}
