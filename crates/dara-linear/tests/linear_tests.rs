#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use dara_linear::{
    CommentId, IssueCreateInput, IssueFilter, IssueId, IssuePriority, LinearApiKey, LinearClient,
    LinearError, StateId, TeamId, UserId, WorkflowStateKind,
};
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
    let client = LinearClient::with_endpoint(key, endpoint)
        .unwrap()
        .with_retry_delay(Duration::ZERO);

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
                .with_priority(IssuePriority::High),
        )
        .await
        .unwrap();
    assert_eq!(created.identifier, "ACM-11");
    assert_eq!(created.priority, IssuePriority::High);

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

    let missing_id = IssueId::from("missing");
    let err = client.add_comment(&missing_id, "note").await.unwrap_err();
    assert!(matches!(err, LinearError::GraphQl(msg) if msg.contains("Entity not found")));

    // Newtype and enum checks
    assert_eq!(IssuePriority::default(), IssuePriority::None);
    assert_eq!(IssuePriority::from_i32(3), IssuePriority::Normal);
    assert_eq!(IssuePriority::from_i32(4), IssuePriority::Low);
    assert_eq!(IssuePriority::from_i32(99), IssuePriority::None);
    for (raw, expected) in [
        ("triage", WorkflowStateKind::Triage),
        ("backlog", WorkflowStateKind::Backlog),
        ("unstarted", WorkflowStateKind::Unstarted),
        ("started", WorkflowStateKind::Started),
        ("completed", WorkflowStateKind::Completed),
        ("canceled", WorkflowStateKind::Canceled),
        ("custom", WorkflowStateKind::Other("custom".to_string())),
    ] {
        let parsed: WorkflowStateKind = serde_json::from_value(json!(raw)).unwrap();
        assert_eq!(parsed, expected);
        assert_eq!(serde_json::to_value(&parsed).unwrap(), json!(raw));
    }
    let tid = TeamId::from("t1".to_string());
    assert_eq!(tid.as_ref(), "t1");
    assert_eq!(tid.to_string(), "t1");
    let sid = StateId::from("s1");
    assert_eq!(sid.as_str(), "s1");
    assert_eq!(StateId::from("s1".to_string()).as_ref(), "s1");
    assert_eq!(StateId::from("s1").to_string(), "s1");
    let uid = UserId::from("u1".to_string());
    assert_eq!(uid.as_str(), "u1");
    assert_eq!(uid.as_ref(), "u1");
    assert_eq!(uid.to_string(), "u1");
    assert_eq!(UserId::from("u1").as_str(), "u1");
    let cid = CommentId::from("c1".to_string());
    assert_eq!(cid.as_str(), "c1");
    assert_eq!(cid.as_ref(), "c1");
    assert_eq!(cid.to_string(), "c1");
    assert_eq!(CommentId::from("c1").as_str(), "c1");
    assert_eq!(IssueId::from("iss-1".to_string()).as_ref(), "iss-1");
    assert_eq!(IssueId::from("iss-1").to_string(), "iss-1");

    // Test teams, workflow_states, list_issues with state_name + after + first clamp, get_issue, update_issue, add_comment ok
    assert!(LinearClient::try_new(LinearApiKey::try_new("lin_api_test_0001").unwrap()).is_ok());

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(body_string_contains("query Teams"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": { "teams": { "nodes": [{ "id": "t1", "key": "ACM", "name": "Acme" }] } }
        })))
        .mount(&server)
        .await;
    assert_eq!(client.teams().await.unwrap()[0].key, "ACM");

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(body_string_contains("query States"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": { "team": { "states": { "nodes": [{ "id": "s1", "name": "In Progress", "type": "started" }] } } }
        })))
        .mount(&server)
        .await;
    let states = client.workflow_states(&tid).await.unwrap();
    assert_eq!(states[0].name, "In Progress");
    assert_eq!(states[0].state_type, WorkflowStateKind::Started);

    let filtered = client
        .list_issues(
            &IssueFilter::new()
                .with_state_name("In Progress")
                .with_after("cursor-1")
                .with_first(999),
        )
        .await
        .unwrap();
    assert_eq!(filtered.nodes.len(), 1);

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(body_string_contains("query GetIssue"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {
                "issue": { "id": "iss-1", "identifier": "ACM-10", "title": "One", "priority": 1 }
            }
        })))
        .mount(&server)
        .await;
    let iss_1 = IssueId::from("iss-1");
    assert_eq!(client.get_issue(&iss_1).await.unwrap().identifier, "ACM-10");

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(body_string_contains("mutation UpdateIssue"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {
                "issueUpdate": {
                    "success": true,
                    "issue": { "id": "iss-1", "identifier": "ACM-10", "title": "Updated", "priority": 2 }
                }
            }
        })))
        .mount(&server)
        .await;
    assert_eq!(
        client
            .update_issue(&iss_1, &dara_linear::IssueUpdateInput::default())
            .await
            .unwrap()
            .title,
        "Updated"
    );

    let err_srv = MockServer::start().await;
    let err_client = LinearClient::with_endpoint(
        LinearApiKey::try_new("lin_api_test_0002").unwrap(),
        format!("{}/graphql", err_srv.uri()),
    )
    .unwrap()
    .with_retry_delay(Duration::ZERO);

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(body_string_contains("mutation AddComment"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": { "commentCreate": { "success": true, "comment": { "id": "c1", "body": "ok" } } }
        })))
        .up_to_n_times(1)
        .mount(&err_srv)
        .await;
    assert_eq!(
        err_client
            .add_comment(&iss_1, "ok")
            .await
            .unwrap()
            .id
            .as_str(),
        "c1"
    );

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(body_string_contains("query Viewer"))
        .respond_with(ResponseTemplate::new(429).set_body_string("rate limited"))
        .up_to_n_times(3)
        .mount(&err_srv)
        .await;
    assert!(matches!(
        err_client.viewer().await,
        Err(LinearError::HttpStatus { status: 429, .. })
    ));

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(body_string_contains("query Teams"))
        .respond_with(ResponseTemplate::new(500).set_body_string("server err"))
        .mount(&err_srv)
        .await;
    assert!(matches!(
        err_client.teams().await,
        Err(LinearError::HttpStatus { status: 500, .. })
    ));

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(body_string_contains("query GetIssue"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "data": null })))
        .mount(&err_srv)
        .await;
    assert!(matches!(
        err_client.get_issue(&IssueId::from("x")).await,
        Err(LinearError::GraphQl(_))
    ));

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(body_string_contains("mutation CreateIssue"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": { "issueCreate": { "success": false, "issue": null } }
        })))
        .mount(&err_srv)
        .await;
    assert!(matches!(
        err_client
            .create_issue(&IssueCreateInput::new("t1", "x"))
            .await,
        Err(LinearError::MutationFailed)
    ));

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(body_string_contains("mutation UpdateIssue"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": { "issueUpdate": { "success": false, "issue": null } }
        })))
        .mount(&err_srv)
        .await;
    assert!(matches!(
        err_client
            .update_issue(&iss_1, &dara_linear::IssueUpdateInput::default())
            .await,
        Err(LinearError::MutationFailed)
    ));

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(body_string_contains("mutation AddComment"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": { "commentCreate": { "success": false, "comment": null } }
        })))
        .mount(&err_srv)
        .await;
    assert!(matches!(
        err_client.add_comment(&iss_1, "nope").await,
        Err(LinearError::MutationFailed)
    ));

    // Trigger graphql Err propagation on workflow_states, list_issues, create_issue, update_issue
    let unreach = LinearClient::with_endpoint(
        LinearApiKey::try_new("lin_api_test_0003").unwrap(),
        "http://127.0.0.1:1/graphql",
    )
    .unwrap();
    assert!(unreach.workflow_states(&tid).await.is_err());
    assert!(unreach.list_issues(&IssueFilter::new()).await.is_err());
    assert!(unreach
        .create_issue(&IssueCreateInput::new("t1", "x"))
        .await
        .is_err());
    assert!(unreach
        .update_issue(&iss_1, &dara_linear::IssueUpdateInput::default())
        .await
        .is_err());

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(body_string_contains("badjson"))
        .respond_with(ResponseTemplate::new(200).set_body_string("not-json"))
        .mount(&err_srv)
        .await;
    let http_err = err_client
        .graphql::<serde_json::Value>("query badjson", json!({}))
        .await
        .unwrap_err();
    assert!(matches!(http_err, LinearError::Http(_)));
    assert!(!http_err.to_string().is_empty());

    let bad_key = LinearApiKey::try_new("lin_api_invalid\r\nheader").unwrap_err();
    assert!(matches!(bad_key, LinearError::InvalidApiKey));
    assert!(!bad_key.to_string().is_empty());

    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(body_string_contains("baddecode"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "data": 123 })))
        .mount(&err_srv)
        .await;
    let dec_err = err_client
        .graphql::<dara_linear::LinearUser>("query baddecode", json!({}))
        .await
        .unwrap_err();
    assert!(matches!(dec_err, LinearError::Decode(_)));
    assert!(!dec_err.to_string().is_empty());

    let status_err = LinearError::HttpStatus {
        status: 500,
        body: "oops".to_string(),
    };
    let gql_err = LinearError::GraphQl("bad".to_string());
    let mut_err = LinearError::MutationFailed;
    for err in [&status_err, &gql_err, &mut_err] {
        assert!(!err.to_string().is_empty() && !format!("{err:?}").is_empty());
    }

    std::env::set_var("LINEAR_API_KEY", "lin_api_env_synthetic_12345");
    assert_eq!(
        LinearApiKey::from_env().unwrap().as_str(),
        "lin_api_env_synthetic_12345"
    );
    std::env::remove_var("LINEAR_API_KEY");
    let env_err = LinearApiKey::from_env().unwrap_err();
    assert!(matches!(env_err, LinearError::InvalidApiKey));
    assert!(!env_err.to_string().is_empty());

    assert!(serde_json::from_str::<IssuePriority>("\"high\"").is_err());
    assert!(serde_json::from_str::<WorkflowStateKind>("123").is_err());
}
