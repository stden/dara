#![allow(clippy::unwrap_used, clippy::expect_used)]

use dara_linear::{IssueCreateInput, IssueFilter, LinearApiKey, LinearClient, LinearError};
use serde_json::json;
use wiremock::{
    matchers::{body_string_contains, header, method, path},
    Mock, MockServer, ResponseTemplate,
};

#[test]
fn api_key_validates_prefix_and_redacts_debug() {
    assert!(matches!(
        LinearApiKey::try_new("wrong_prefix"),
        Err(LinearError::InvalidApiKey)
    ));
    let key = LinearApiKey::try_new("lin_api_test_0001").unwrap();
    assert!(!format!("{key:?}").contains("lin_api_test_0001"));
}

#[tokio::test]
async fn linear_client_queries_mutates_and_retries_rate_limits() {
    let server = MockServer::start().await;
    let endpoint = format!("{}/graphql", server.uri());
    let key = LinearApiKey::try_new("lin_api_test_0001").unwrap();
    let client = LinearClient::with_endpoint(key, endpoint).unwrap();

    // First request returns 429, second returns 200
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(header("authorization", "lin_api_test_0001"))
        .and(body_string_contains("query Viewer"))
        .respond_with(ResponseTemplate::new(429))
        .up_to_n_times(1)
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(body_string_contains("query Viewer"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {
                "viewer": {
                    "id": "usr-alice",
                    "name": "Alice Example",
                    "email": "alice@example.com",
                    "active": true
                }
            }
        })))
        .mount(&server)
        .await;

    let viewer = client.viewer().await.unwrap();
    assert_eq!(viewer.name, "Alice Example");

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(body_string_contains("query Issues"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {
                "issues": {
                    "nodes": [{
                        "id": "iss-1",
                        "identifier": "ACM-10",
                        "title": "Ship OAuth 2.1 DCR",
                        "priority": 1
                    }],
                    "pageInfo": { "hasNextPage": false, "endCursor": null }
                }
            }
        })))
        .mount(&server)
        .await;

    let page = client
        .list_issues(&IssueFilter::new().with_team_id("team-acme").with_first(10))
        .await
        .unwrap();
    assert_eq!(page.nodes.len(), 1);
    assert_eq!(page.nodes[0].identifier, "ACM-10");

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(body_string_contains("mutation CreateIssue"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {
                "issueCreate": {
                    "success": true,
                    "issue": {
                        "id": "iss-2",
                        "identifier": "ACM-11",
                        "title": "Verify CSP rules",
                        "priority": 2
                    }
                }
            }
        })))
        .mount(&server)
        .await;

    let created = client
        .create_issue(
            &IssueCreateInput::new("team-acme", "Verify CSP rules")
                .with_description("Ensure zero inline scripts")
                .with_priority(2),
        )
        .await
        .unwrap();
    assert_eq!(created.identifier, "ACM-11");

    // GraphQL errors map to LinearError::GraphQl
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(body_string_contains("mutation AddComment"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": null,
            "errors": [{ "message": "Entity not found" }]
        })))
        .mount(&server)
        .await;

    let err = client.add_comment("missing", "note").await.unwrap_err();
    assert!(matches!(err, LinearError::GraphQl(msg) if msg.contains("Entity not found")));
}
