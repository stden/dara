#![allow(clippy::unwrap_used, clippy::expect_used)]

use dara_gsheets::{
    AssertionKey, AuthConfig, ServiceAccountKey, SheetsClient, ValueInputOption, ValueRange,
};
use serde_json::json;
use wiremock::{
    matchers::{body_string_contains, header, method, path},
    Mock, MockServer, ResponseTemplate,
};

#[tokio::test]
async fn service_account_jwt_exchange_caches_token_and_executes_sheet_operations() {
    let server = MockServer::start().await;

    // Runtime-generated random secret (zero static keys in Git)
    let mut secret = [0u8; 32];
    getrandom::getrandom(&mut secret).unwrap();

    let sa_key = ServiceAccountKey::with_assertion_key(
        "acme-bot@acme-project.iam.gserviceaccount.com",
        format!("{}/oauth/token", server.uri()),
        Some("key-01".to_string()),
        AssertionKey::Hs256Secret(secret.to_vec()),
    );

    // Token endpoint must only be called ONCE across multiple Sheets API requests due to caching!
    Mock::given(method("POST"))
        .and(path("/oauth/token"))
        .and(body_string_contains("jwt-bearer"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "cached-oauth-token-001",
            "expires_in": 3600
        })))
        .expect(1)
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v4/spreadsheets/sheet-123"))
        .and(header("authorization", "Bearer cached-oauth-token-001"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "spreadsheetId": "sheet-123",
            "properties": { "title": "Acme Q4 Forecast" },
            "sheets": [{
                "properties": { "sheetId": 0, "title": "Summary", "index": 0 }
            }]
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v4/spreadsheets/sheet-123/values/Summary%21A1%3AB2"))
        .and(header("authorization", "Bearer cached-oauth-token-001"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "range": "Summary!A1:B2",
            "majorDimension": "ROWS",
            "values": [
                ["Account", "Amount"],
                ["Alice", "250"]
            ]
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/v4/spreadsheets/sheet-123/values:batchUpdate"))
        .and(header("authorization", "Bearer cached-oauth-token-001"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "spreadsheetId": "sheet-123",
            "totalUpdatedRows": 1,
            "totalUpdatedCells": 2
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/v4/spreadsheets/sheet-123:batchUpdate"))
        .and(header("authorization", "Bearer cached-oauth-token-001"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "spreadsheetId": "sheet-123",
            "replies": [{}]
        })))
        .mount(&server)
        .await;

    let client = SheetsClient::with_base_url(
        AuthConfig::service_account(sa_key),
        format!("{}/v4", server.uri()),
    )
    .unwrap();

    let meta = client.get_spreadsheet("sheet-123").await.unwrap();
    assert_eq!(meta.properties.title, "Acme Q4 Forecast");
    assert_eq!(meta.sheets[0].properties.title, "Summary");

    let range = client
        .get_values("sheet-123", "Summary!A1:B2")
        .await
        .unwrap();
    assert_eq!(range.values.len(), 2);
    assert_eq!(range.values[1][0], json!("Alice"));

    let batch_val = client
        .batch_update_values(
            "sheet-123",
            ValueInputOption::UserEntered,
            &[ValueRange::rows(
                "Summary!A3:B3",
                vec![vec![json!("Bob"), json!(400)]],
            )],
        )
        .await
        .unwrap();
    assert_eq!(batch_val.total_updated_cells, Some(2));

    let struct_resp = client
        .batch_update(
            "sheet-123",
            vec![json!({ "addSheet": { "properties": { "title": "Archive" } } })],
        )
        .await
        .unwrap();
    assert_eq!(struct_resp.replies.len(), 1);
}
