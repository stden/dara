#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use dara_google_auth::{
    AccessToken, AssertionKey, Credentials, GoogleAuthError, OAuthScope, ServiceAccountKey,
    TokenProvider, DEFAULT_REFRESH_MARGIN,
};
use serde_json::json;
use wiremock::{matchers::method, Mock, MockServer, ResponseTemplate};

fn service_account(token_uri: &str) -> Credentials {
    let key = ServiceAccountKey::with_assertion_key(
        "acme-bot@example.com",
        token_uri,
        None,
        AssertionKey::Hs256Secret(vec![7u8; 32]),
    );
    Credentials::service_account(key, vec![OAuthScope::webmasters_readonly()])
}

async fn mount_token(server: &MockServer, token: &str, expires_in: u64, times: u64) {
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": token,
            "expires_in": expires_in
        })))
        .up_to_n_times(times)
        .expect(times)
        .mount(server)
        .await;
}

#[tokio::test]
async fn static_access_token_is_returned_without_network() {
    let provider = TokenProvider::new(
        Credentials::access_token("ya29.static"),
        reqwest::Client::new(),
    );
    assert_eq!(
        provider.access_token().await.unwrap().as_str(),
        "ya29.static"
    );
    let from_token = Credentials::access_token(AccessToken::from("ya29.other"));
    assert!(matches!(from_token, Credentials::AccessToken(_)));
}

#[tokio::test]
async fn service_account_token_is_cached_and_shared_between_clones() {
    let server = MockServer::start().await;
    mount_token(&server, "ya29.cached", 3600, 1).await;

    let provider = TokenProvider::new(
        service_account(&format!("{}/token", server.uri())),
        reqwest::Client::new(),
    );
    let clone = provider.clone();
    assert_eq!(
        provider.access_token().await.unwrap().as_str(),
        "ya29.cached"
    );
    assert_eq!(
        provider.access_token().await.unwrap().as_str(),
        "ya29.cached"
    );
    assert_eq!(clone.access_token().await.unwrap().as_str(), "ya29.cached");
}

#[tokio::test]
async fn token_inside_refresh_margin_is_refreshed_early() {
    let server = MockServer::start().await;
    mount_token(&server, "ya29.short-1", 30, 1).await;
    mount_token(&server, "ya29.short-2", 30, 1).await;

    let provider = TokenProvider::new(
        service_account(&format!("{}/token", server.uri())),
        reqwest::Client::new(),
    );
    assert!(DEFAULT_REFRESH_MARGIN > Duration::from_secs(30));
    assert_eq!(
        provider.access_token().await.unwrap().as_str(),
        "ya29.short-1"
    );
    assert_eq!(
        provider.access_token().await.unwrap().as_str(),
        "ya29.short-2"
    );
}

#[tokio::test]
async fn custom_refresh_margin_keeps_short_lived_tokens() {
    let server = MockServer::start().await;
    mount_token(&server, "ya29.short", 30, 1).await;

    let provider = TokenProvider::new(
        service_account(&format!("{}/token", server.uri())),
        reqwest::Client::new(),
    )
    .with_refresh_margin(Duration::from_secs(5));
    assert_eq!(
        provider.access_token().await.unwrap().as_str(),
        "ya29.short"
    );
    assert_eq!(
        provider.access_token().await.unwrap().as_str(),
        "ya29.short"
    );
}

#[tokio::test]
async fn unrepresentable_expiry_is_treated_as_already_stale() {
    let server = MockServer::start().await;
    mount_token(&server, "ya29.forever-1", u64::MAX, 1).await;
    mount_token(&server, "ya29.forever-2", u64::MAX, 1).await;

    let provider = TokenProvider::new(
        service_account(&format!("{}/token", server.uri())),
        reqwest::Client::new(),
    )
    .with_refresh_margin(Duration::ZERO);
    assert_eq!(
        provider.access_token().await.unwrap().as_str(),
        "ya29.forever-1"
    );
    assert_eq!(
        provider.access_token().await.unwrap().as_str(),
        "ya29.forever-2"
    );
}

#[tokio::test]
async fn invalidate_forces_a_new_exchange() {
    let server = MockServer::start().await;
    mount_token(&server, "ya29.first", 3600, 1).await;
    mount_token(&server, "ya29.second", 3600, 1).await;

    let provider = TokenProvider::new(
        service_account(&format!("{}/token", server.uri())),
        reqwest::Client::new(),
    );
    assert_eq!(
        provider.access_token().await.unwrap().as_str(),
        "ya29.first"
    );
    provider.invalidate().await;
    assert_eq!(
        provider.access_token().await.unwrap().as_str(),
        "ya29.second"
    );
}

#[tokio::test]
async fn exchange_failures_propagate_and_are_not_cached() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(500).set_body_string("unavailable"))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    mount_token(&server, "ya29.recovered", 3600, 1).await;

    let provider = TokenProvider::new(
        service_account(&format!("{}/token", server.uri())),
        reqwest::Client::new(),
    );
    let err = provider.access_token().await.unwrap_err();
    assert!(matches!(
        err,
        GoogleAuthError::TokenExchange { status: 500, .. }
    ));
    assert_eq!(
        provider.access_token().await.unwrap().as_str(),
        "ya29.recovered"
    );
}

#[test]
fn debug_output_redacts_tokens() {
    let provider = TokenProvider::new(
        Credentials::access_token("ya29.secret-value"),
        reqwest::Client::new(),
    );
    let rendered = format!("{provider:?}");
    assert!(rendered.contains("TokenProvider"));
    assert!(!rendered.contains("secret-value"));
}
