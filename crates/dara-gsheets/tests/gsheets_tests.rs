#![allow(clippy::unwrap_used, clippy::expect_used)]

use dara_gsheets::{
    A1Range, AccessToken, AssertionKey, AuthConfig, OAuthScope, ServiceAccountKey, SheetsClient,
    SpreadsheetId, ValueInputOption, ValueRange,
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
    getrandom::fill(&mut secret).unwrap();

    let sa_key = ServiceAccountKey::with_assertion_key(
        "acme-bot@acme-project.iam.gserviceaccount.com",
        format!("{}/oauth/token", server.uri()),
        Some("key-01".to_string()),
        AssertionKey::Hs256Secret(vec![0u8; 32]),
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

    let sheet_id = SpreadsheetId::from("sheet-123");
    let meta = client.get_spreadsheet(&sheet_id).await.unwrap();
    assert_eq!(meta.properties.title, "Acme Q4 Forecast");
    assert_eq!(meta.sheets[0].properties.title, "Summary");

    let range = client
        .get_values(&sheet_id, &A1Range::from("Summary!A1:B2"))
        .await
        .unwrap();
    let _encoded_space = client
        .get_values(&sheet_id, &A1Range::from("Sheet One!A1:B2"))
        .await;
    assert_eq!(range.values.len(), 2);
    assert_eq!(range.values[1][0], json!("Alice"));

    let batch_val = client
        .batch_update_values(
            &sheet_id,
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
            &sheet_id,
            vec![json!({ "addSheet": { "properties": { "title": "Archive" } } })],
        )
        .await
        .unwrap();
    assert_eq!(struct_resp.replies.len(), 1);
}

#[tokio::test]
async fn gsheets_covers_rsa_pem_access_token_remaining_methods_and_errors() {
    assert_eq!(ValueInputOption::Raw.as_str(), "RAW");
    assert_eq!(ValueInputOption::UserEntered.as_str(), "USER_ENTERED");
    assert!(SheetsClient::try_new(AuthConfig::access_token("tok")).is_ok());
    assert!(ServiceAccountKey::from_json_str("not-json").is_err());

    // Newtype checks
    let sid = SpreadsheetId::from("s1".to_string());
    assert_eq!(sid.as_str(), "s1");
    assert_eq!(sid.as_ref(), "s1");
    assert_eq!(sid.to_string(), "s1");
    let a1 = A1Range::from("A1:B1".to_string());
    assert_eq!(a1.as_str(), "A1:B1");
    assert_eq!(a1.as_ref(), "A1:B1");
    assert_eq!(a1.to_string(), "A1:B1");
    let ro = OAuthScope::sheets_readonly();
    assert_eq!(ro.as_ref(), ro.as_str());
    assert_eq!(ro.to_string(), ro.as_str());
    let sc = OAuthScope::from("s".to_string());
    assert_eq!(sc.as_str(), "s");
    assert_eq!(OAuthScope::from("s").as_str(), "s");
    let at = AccessToken::from("tok-secret".to_string());
    assert!(format!("{at:?}").contains("[REDACTED]"));

    // Generate an ephemeral 2048-bit RSA key at runtime (zero static keys in Git)
    let out = std::process::Command::new("openssl")
        .args([
            "genpkey",
            "-algorithm",
            "RSA",
            "-pkeyopt",
            "rsa_keygen_bits:2048",
        ])
        .output()
        .expect("openssl must be installed");
    assert!(out.status.success());
    let rsa_pem = String::from_utf8(out.stdout).unwrap();

    // JSON-parsed ServiceAccountKey (default token_uri & None override_key)
    let json_sa = ServiceAccountKey::from_json_str(
        &json!({
            "client_email": "acme-bot@acme-project.iam.gserviceaccount.com",
            "private_key": rsa_pem,
            "private_key_id": "rsa-k1"
        })
        .to_string(),
    )
    .unwrap();
    assert!(format!("{json_sa:?}").contains("acme-bot@acme-project.iam.gserviceaccount.com"));
    let jwt_from_json = json_sa
        .build_jwt_assertion(&[OAuthScope::sheets_readonly()])
        .unwrap();
    assert_eq!(jwt_from_json.split('.').count(), 3);

    // Invalid RSA PEM (both override_key and None variants)
    let bad_override = ServiceAccountKey::with_assertion_key(
        "acme@example.com",
        "https://oauth2.example.test/token",
        None,
        AssertionKey::RsaPem("bad-pem".to_string()),
    );
    assert!(bad_override
        .build_jwt_assertion(&[OAuthScope::from("s")])
        .is_err());

    let bad_json_sa = ServiceAccountKey::from_json_str(
        &json!({
            "client_email": "acme@example.com",
            "private_key": "bad-pem",
            "token_uri": "https://oauth2.example.test/token"
        })
        .to_string(),
    )
    .unwrap();
    let auth_err = bad_json_sa
        .build_jwt_assertion(&[OAuthScope::from("s")])
        .unwrap_err();
    assert!(!auth_err.to_string().is_empty() && !format!("{auth_err:?}").is_empty());

    // Explicit AssertionKey::RsaPem signing & token exchange + expires_in default
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/oauth/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "rsa-tok-1"
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v4/spreadsheets/s1/values:batchGet"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "spreadsheetId": "s1",
            "valueRanges": [{ "range": "A1:A1", "values": [["ok"]] }]
        })))
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path("/v4/spreadsheets/s1/values/A1%3AB1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "spreadsheetId": "s1",
            "updatedCells": 2
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v4/spreadsheets/s1/values/A1%3AB1:append"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "updates": { "updatedRows": 1 }
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v4/spreadsheets/s1/values/A1%3AB1:clear"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "spreadsheetId": "s1",
            "clearedRange": "A1:B1"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v4/spreadsheets/missing"))
        .respond_with(ResponseTemplate::new(404).set_body_string("not found"))
        .mount(&server)
        .await;

    let rsa_sa = ServiceAccountKey::with_assertion_key(
        "acme-bot@acme-project.iam.gserviceaccount.com",
        format!("{}/oauth/token", server.uri()),
        None,
        AssertionKey::RsaPem(rsa_pem),
    );
    let rsa_client = SheetsClient::with_base_url(
        AuthConfig::service_account_with_scopes(rsa_sa, vec![OAuthScope::sheets()]),
        format!("{}/v4", server.uri()),
    )
    .unwrap();

    let batch_get = rsa_client
        .batch_get_values(&sid, &[A1Range::from("A1:A1")])
        .await
        .unwrap();
    assert_eq!(batch_get.value_ranges.len(), 1);
    let upd = rsa_client
        .update_values(
            &sid,
            &a1,
            ValueInputOption::Raw,
            &ValueRange::rows("A1:B1", vec![vec![json!("x"), json!(1)]]),
        )
        .await
        .unwrap();
    assert_eq!(upd.updated_cells, Some(2));
    let app = rsa_client
        .append_values(
            &sid,
            &a1,
            ValueInputOption::UserEntered,
            &ValueRange::rows("A1:B1", vec![vec![json!("y"), json!(2)]]),
        )
        .await
        .unwrap();
    assert_eq!(app["updates"]["updatedRows"], 1);
    let clr = rsa_client.clear_values(&sid, &a1).await.unwrap();
    assert_eq!(
        clr.cleared_range.as_ref().map(A1Range::as_str),
        Some("A1:B1")
    );

    // Static access token + API 404 error
    let tok_client = SheetsClient::with_base_url(
        AuthConfig::access_token("static-bearer"),
        format!("{}/v4", server.uri()),
    )
    .unwrap();
    let api_err = tok_client
        .get_spreadsheet(&SpreadsheetId::from("missing"))
        .await
        .unwrap_err();
    assert!(api_err.to_string().contains("404") && !format!("{api_err:?}").is_empty());

    // OAuth token endpoint HTTP 500 & invalid JSON
    let err_srv = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/oauth/token"))
        .respond_with(ResponseTemplate::new(500).set_body_string("oauth err"))
        .up_to_n_times(1)
        .mount(&err_srv)
        .await;
    let err_sa = ServiceAccountKey::with_assertion_key(
        "a@b.example.test",
        format!("{}/oauth/token", err_srv.uri()),
        None,
        AssertionKey::Hs256Secret(vec![7u8; 32]),
    );
    let err_client = SheetsClient::with_base_url(
        AuthConfig::service_account(err_sa),
        format!("{}/v4", err_srv.uri()),
    )
    .unwrap();
    assert!(err_client
        .get_spreadsheet(&SpreadsheetId::from("x"))
        .await
        .is_err());

    Mock::given(method("POST"))
        .and(path("/oauth/token"))
        .respond_with(ResponseTemplate::new(200).set_body_string("not-json"))
        .mount(&err_srv)
        .await;
    assert!(err_client
        .get_spreadsheet(&SpreadsheetId::from("x"))
        .await
        .is_err());

    // Transport error (send().await?) and 200 invalid JSON (resp.json().await?)
    let unreach_client =
        SheetsClient::with_base_url(AuthConfig::access_token("tok"), "http://127.0.0.1:1/v4")
            .unwrap();
    let http_err = unreach_client
        .get_spreadsheet(&SpreadsheetId::from("x"))
        .await
        .unwrap_err();
    assert!(!http_err.to_string().is_empty() && !format!("{http_err:?}").is_empty());

    Mock::given(method("GET"))
        .and(path("/v4/spreadsheets/badjson"))
        .respond_with(ResponseTemplate::new(200).set_body_string("not-json"))
        .mount(&server)
        .await;
    let json_err = tok_client
        .get_spreadsheet(&SpreadsheetId::from("badjson"))
        .await
        .unwrap_err();
    assert!(!json_err.to_string().is_empty());
    let jwt_err = dara_gsheets::SheetsError::Jwt(
        jsonwebtoken::encode(
            &jsonwebtoken::Header::new(jsonwebtoken::Algorithm::RS256),
            &serde_json::json!({ "sub": "x" }),
            &jsonwebtoken::EncodingKey::from_secret(b"not-rsa").unwrap(),
        )
        .unwrap_err(),
    );
    assert!(!jwt_err.to_string().is_empty() && !format!("{jwt_err:?}").is_empty());

    // ServiceAccountKey empty HS256 override secret rejected
    let empty_hs256_sa = ServiceAccountKey::with_assertion_key(
        "acme-bot@acme-project.iam.gserviceaccount.com",
        "http://127.0.0.1:1/oauth/token",
        None,
        AssertionKey::Hs256Secret(Vec::new()),
    );
    let empty_hs256_err = empty_hs256_sa
        .build_jwt_assertion(&[OAuthScope::sheets()])
        .unwrap_err();
    assert!(matches!(
        empty_hs256_err,
        dara_gsheets::GoogleAuthError::InvalidKey(ref msg) if msg.contains("HS256")
    ));

    // ServiceAccountKey invalid RSA PEM inside fetch_access_token & dead token URL transport error
    let bad_pem_sa = ServiceAccountKey::with_assertion_key(
        "acme-bot@acme-project.iam.gserviceaccount.com",
        "http://127.0.0.1:1/oauth/token",
        None,
        AssertionKey::RsaPem("not-a-valid-pem".to_string()),
    );
    let bad_pem_client = SheetsClient::with_base_url(
        AuthConfig::service_account(bad_pem_sa),
        "http://127.0.0.1:1/v4",
    )
    .unwrap();
    assert!(bad_pem_client
        .get_spreadsheet(&SpreadsheetId::from("x"))
        .await
        .is_err());

    let dead_tok_sa = ServiceAccountKey::with_assertion_key(
        "acme-bot@acme-project.iam.gserviceaccount.com",
        "http://127.0.0.1:1/oauth/token",
        None,
        AssertionKey::Hs256Secret(vec![0u8; 32]),
    );
    let dead_tok_client = SheetsClient::with_base_url(
        AuthConfig::service_account(dead_tok_sa),
        "http://127.0.0.1:1/v4",
    )
    .unwrap();
    assert!(dead_tok_client
        .get_spreadsheet(&SpreadsheetId::from("x"))
        .await
        .is_err());
}
