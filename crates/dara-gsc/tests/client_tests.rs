#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use dara_gsc::{
    AssertionKey, Credentials, GoogleAuthError, GscClient, GscError, OAuthScope, ServiceAccountKey,
    DEFAULT_SEARCH_CONSOLE_BASE_URL, WEBMASTERS_READONLY_SCOPE, WEBMASTERS_SCOPE,
};
use serde_json::json;
use wiremock::{
    matchers::{body_string_contains, header, method, path},
    Mock, MockServer, ResponseTemplate,
};

async fn mount_sites_error(server: &MockServer, status: u16, body: &str) {
    Mock::given(method("GET"))
        .and(path("/webmasters/v3/sites"))
        .respond_with(ResponseTemplate::new(status).set_body_string(body))
        .mount(server)
        .await;
}

#[tokio::test]
async fn google_error_envelopes_map_to_api_errors() {
    let server = MockServer::start().await;
    let body = json!({
        "error": {
            "code": 403,
            "message": "User does not have sufficient permission for site 'sc-domain:example.com'.",
            "status": "PERMISSION_DENIED",
            "errors": [
                { "message": "insufficient permission", "domain": "global" },
                { "message": "insufficient permission", "domain": "global", "reason": "forbidden" }
            ]
        }
    });
    mount_sites_error(&server, 403, &body.to_string()).await;

    let err = common::client(&server).list_sites().await.unwrap_err();
    match &err {
        GscError::Api {
            http_status,
            status,
            reason,
            message,
        } => {
            assert_eq!(*http_status, 403);
            assert_eq!(status.as_deref(), Some("PERMISSION_DENIED"));
            assert_eq!(reason.as_deref(), Some("forbidden"));
            assert!(message.starts_with("User does not have sufficient permission"));
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert!(err.to_string().contains("HTTP 403"));
}

#[tokio::test]
async fn minimal_and_non_json_error_bodies_are_kept() {
    let server = MockServer::start().await;
    mount_sites_error(&server, 404, r#"{"error":{"message":"Not found."}}"#).await;
    let err = common::client(&server).list_sites().await.unwrap_err();
    assert!(matches!(
        err,
        GscError::Api { http_status: 404, status: None, reason: None, ref message } if message == "Not found."
    ));

    let server = MockServer::start().await;
    mount_sites_error(&server, 502, "<html>Bad Gateway</html>").await;
    let err = common::client(&server).list_sites().await.unwrap_err();
    assert!(matches!(
        err,
        GscError::Api { http_status: 502, ref message, .. } if message == "<html>Bad Gateway</html>"
    ));
}

#[tokio::test]
async fn transport_and_decode_failures_are_distinguished() {
    let unreachable = GscClient::with_base_url(
        Credentials::access_token(common::TOKEN),
        "http://127.0.0.1:1",
    )
    .unwrap();
    let err = unreachable.list_sites().await.unwrap_err();
    assert!(matches!(err, GscError::Http(_)));
    assert!(err.to_string().contains("HTTP transport error"));

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/webmasters/v3/sites"))
        .respond_with(ResponseTemplate::new(200).set_body_string("not-json"))
        .mount(&server)
        .await;
    let err = common::client(&server).list_sites().await.unwrap_err();
    assert!(matches!(err, GscError::Decode(_)));
    assert!(err.to_string().contains("invalid Search Console response"));
}

#[tokio::test]
async fn service_account_tokens_are_exchanged_once_and_reused() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .and(body_string_contains("jwt-bearer"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "ya29.service-account",
            "expires_in": 3600
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/webmasters/v3/sites"))
        .and(header("authorization", "Bearer ya29.service-account"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "siteEntry": [] })))
        .expect(2)
        .mount(&server)
        .await;

    let key = ServiceAccountKey::with_assertion_key(
        "acme-bot@example.com",
        format!("{}/token", server.uri()),
        None,
        AssertionKey::Hs256Secret(vec![3u8; 32]),
    );
    let client = GscClient::with_base_url(
        Credentials::service_account(key, vec![OAuthScope::webmasters_readonly()]),
        server.uri(),
    )
    .unwrap();
    client.list_sites().await.unwrap();
    client.clone().list_sites().await.unwrap();
}

#[tokio::test]
async fn token_failures_surface_as_auth_errors() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({ "error": "invalid_grant" })))
        .mount(&server)
        .await;
    let key = ServiceAccountKey::with_assertion_key(
        "acme-bot@example.com",
        format!("{}/token", server.uri()),
        None,
        AssertionKey::Hs256Secret(vec![3u8; 32]),
    );
    let client = GscClient::with_base_url(
        Credentials::service_account(key, vec![OAuthScope::webmasters()]),
        server.uri(),
    )
    .unwrap();
    let err = client.list_sites().await.unwrap_err();
    assert!(matches!(
        err,
        GscError::Auth(GoogleAuthError::TokenExchange { status: 400, .. })
    ));
    assert!(err.to_string().contains("invalid_grant"));
}

#[test]
fn default_client_targets_google_and_redacts_tokens() {
    let client = GscClient::new(Credentials::access_token("ya29.secret-value")).unwrap();
    let rendered = format!("{client:?}");
    assert!(rendered.contains(DEFAULT_SEARCH_CONSOLE_BASE_URL));
    assert!(!rendered.contains("secret-value"));
    assert_eq!(
        DEFAULT_SEARCH_CONSOLE_BASE_URL,
        "https://searchconsole.googleapis.com"
    );
    assert!(WEBMASTERS_SCOPE.ends_with("/webmasters"));
    assert!(WEBMASTERS_READONLY_SCOPE.ends_with("/webmasters.readonly"));
}
