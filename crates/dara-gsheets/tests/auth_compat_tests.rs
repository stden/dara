#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The authentication types moved to `dara-google-auth`; these tests pin the
//! re-exported paths and the conversion of its errors into `SheetsError`.

use dara_gsheets::{
    auth::{self, AuthConfig},
    GoogleAuthError, SheetsClient, SheetsError, SpreadsheetId,
};

#[test]
fn legacy_auth_paths_still_resolve() {
    assert_eq!(
        auth::DEFAULT_GOOGLE_TOKEN_URI,
        dara_gsheets::DEFAULT_GOOGLE_TOKEN_URI
    );
    assert_eq!(auth::OAuthScope::sheets().as_str(), auth::SHEETS_SCOPE);
    assert_eq!(
        auth::OAuthScope::sheets_readonly().as_str(),
        auth::SHEETS_READONLY_SCOPE
    );
    let token = auth::AccessToken::from("ya29.synthetic");
    assert!(matches!(
        AuthConfig::access_token(token),
        AuthConfig::AccessToken(_)
    ));
}

#[test]
fn google_auth_errors_convert_into_matching_sheets_variants() {
    let jwt_error = jsonwebtoken::encode(
        &jsonwebtoken::Header::new(jsonwebtoken::Algorithm::RS256),
        &serde_json::json!({ "sub": "acme" }),
        &jsonwebtoken::EncodingKey::from_secret(b"not-rsa").unwrap(),
    )
    .unwrap_err();
    assert!(matches!(
        SheetsError::from(GoogleAuthError::Jwt(jwt_error)),
        SheetsError::Jwt(_)
    ));

    let invalid_key = SheetsError::from(GoogleAuthError::InvalidKey("bad".to_string()));
    assert!(matches!(invalid_key, SheetsError::Auth(ref msg) if msg.contains("bad")));

    let key_error: SheetsError = auth::ServiceAccountKey::from_json_str("not-json")
        .unwrap_err()
        .into();
    assert!(matches!(key_error, SheetsError::Auth(_)));
}

#[tokio::test]
async fn unreachable_token_endpoint_surfaces_as_http_error() {
    let key = auth::ServiceAccountKey::with_assertion_key(
        "acme-bot@example.com",
        "http://127.0.0.1:1/token",
        None,
        auth::AssertionKey::Hs256Secret(vec![1u8; 32]),
    );
    let client =
        SheetsClient::with_base_url(AuthConfig::service_account(key), "http://127.0.0.1:1/v4")
            .unwrap();
    let err = client
        .get_spreadsheet(&SpreadsheetId::from("acme"))
        .await
        .unwrap_err();
    assert!(matches!(err, SheetsError::Http(_)));
}
