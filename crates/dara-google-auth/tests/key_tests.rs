#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use dara_google_auth::{
    AccessToken, AssertionKey, GoogleAuthError, OAuthScope, ServiceAccountKey,
    DEFAULT_GOOGLE_TOKEN_URI, SHEETS_READONLY_SCOPE, SHEETS_SCOPE, WEBMASTERS_READONLY_SCOPE,
    WEBMASTERS_SCOPE,
};
use jsonwebtoken::{decode, decode_header, Algorithm, DecodingKey, Validation};
use serde_json::{json, Value};
use wiremock::{
    matchers::{body_string_contains, header, method, path},
    Mock, MockServer, ResponseTemplate,
};

const CLIENT_EMAIL: &str = "acme-bot@example.com";
const TOKEN_URI: &str = "https://auth.example.test/token";

fn random_secret() -> Vec<u8> {
    let mut secret = vec![0u8; 32];
    getrandom::fill(&mut secret).unwrap();
    secret
}

/// Generates an ephemeral 2048-bit RSA key at runtime so no key material lives in Git.
fn generate_rsa_pem() -> String {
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
    String::from_utf8(out.stdout).unwrap()
}

fn hs256_key(token_uri: &str, secret: &[u8]) -> ServiceAccountKey {
    ServiceAccountKey::with_assertion_key(
        CLIENT_EMAIL,
        token_uri,
        Some("key-01".to_string()),
        AssertionKey::Hs256Secret(secret.to_vec()),
    )
}

fn decode_claims(jwt: &str, secret: &[u8], audience: &str) -> Value {
    let mut validation = Validation::new(Algorithm::HS256);
    validation.set_audience(&[audience]);
    decode::<Value>(jwt, &DecodingKey::from_secret(secret).unwrap(), &validation)
        .unwrap()
        .claims
}

#[test]
fn parses_service_account_json_and_defaults_token_uri() {
    let key = ServiceAccountKey::from_json_str(
        &json!({
            "type": "service_account",
            "client_email": CLIENT_EMAIL,
            "private_key": "unused",
            "private_key_id": "key-01"
        })
        .to_string(),
    )
    .unwrap();
    assert_eq!(key.client_email, CLIENT_EMAIL);
    assert_eq!(key.private_key_id.as_deref(), Some("key-01"));
    assert_eq!(key.token_uri, DEFAULT_GOOGLE_TOKEN_URI);

    let explicit = ServiceAccountKey::from_json_str(
        &json!({ "client_email": CLIENT_EMAIL, "private_key": "unused", "token_uri": TOKEN_URI })
            .to_string(),
    )
    .unwrap();
    assert_eq!(explicit.token_uri, TOKEN_URI);
    assert!(explicit.private_key_id.is_none());
}

#[test]
fn rejects_invalid_or_incomplete_key_json() {
    let not_json = ServiceAccountKey::from_json_str("not-json").unwrap_err();
    assert!(matches!(not_json, GoogleAuthError::InvalidKey(_)));
    assert!(not_json.to_string().contains("invalid service-account key"));

    let missing = ServiceAccountKey::from_json_str(r#"{"client_email":"a@example.com"}"#);
    assert!(matches!(missing, Err(GoogleAuthError::InvalidKey(_))));
}

#[test]
fn reads_key_from_file_and_reports_unreadable_paths() {
    let file = std::env::temp_dir().join(format!("dara-google-auth-{}.json", std::process::id()));
    std::fs::write(
        &file,
        json!({ "client_email": CLIENT_EMAIL, "private_key": "unused" }).to_string(),
    )
    .unwrap();
    let key = ServiceAccountKey::from_file(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    assert_eq!(key.client_email, CLIENT_EMAIL);

    let missing = ServiceAccountKey::from_file(&file).unwrap_err();
    assert!(matches!(missing, GoogleAuthError::InvalidKey(ref msg) if msg.contains("cannot read")));
}

#[test]
fn with_token_uri_redirects_the_assertion_audience() {
    let secret = random_secret();
    let key = hs256_key(DEFAULT_GOOGLE_TOKEN_URI, &secret).with_token_uri(TOKEN_URI);
    assert_eq!(key.token_uri, TOKEN_URI);
    let jwt = key.build_jwt_assertion(&[OAuthScope::sheets()]).unwrap();
    assert_eq!(decode_claims(&jwt, &secret, TOKEN_URI)["aud"], TOKEN_URI);
}

#[test]
fn hs256_assertion_carries_issuer_scopes_audience_and_one_hour_lifetime() {
    let secret = random_secret();
    let key = hs256_key(TOKEN_URI, &secret);
    let jwt = key
        .build_jwt_assertion(&[OAuthScope::webmasters_readonly(), OAuthScope::sheets()])
        .unwrap();

    let jwt_header = decode_header(&jwt).unwrap();
    assert_eq!(jwt_header.alg, Algorithm::HS256);
    assert_eq!(jwt_header.kid.as_deref(), Some("key-01"));
    assert_eq!(jwt_header.typ.as_deref(), Some("JWT"));

    let claims = decode_claims(&jwt, &secret, TOKEN_URI);
    assert_eq!(claims["iss"], CLIENT_EMAIL);
    assert_eq!(
        claims["scope"],
        format!("{WEBMASTERS_READONLY_SCOPE} {SHEETS_SCOPE}")
    );
    let lifetime = claims["exp"].as_i64().unwrap() - claims["iat"].as_i64().unwrap();
    assert_eq!(lifetime, 3600);
}

#[test]
fn rs256_assertions_sign_with_json_private_key_or_explicit_pem() {
    let pem = generate_rsa_pem();
    let from_json = ServiceAccountKey::from_json_str(
        &json!({ "client_email": CLIENT_EMAIL, "private_key": pem }).to_string(),
    )
    .unwrap();
    let jwt = from_json
        .build_jwt_assertion(&[OAuthScope::webmasters()])
        .unwrap();
    assert_eq!(decode_header(&jwt).unwrap().alg, Algorithm::RS256);
    assert!(decode_header(&jwt).unwrap().kid.is_none());

    let explicit = ServiceAccountKey::with_assertion_key(
        CLIENT_EMAIL,
        TOKEN_URI,
        None,
        AssertionKey::RsaPem(pem),
    );
    let jwt = explicit.build_jwt_assertion(&[]).unwrap();
    assert_eq!(jwt.split('.').count(), 3);
}

#[test]
fn invalid_rsa_pem_is_reported_as_invalid_key() {
    let from_json = ServiceAccountKey::from_json_str(
        &json!({ "client_email": CLIENT_EMAIL, "private_key": "not-a-pem" }).to_string(),
    )
    .unwrap();
    let err = from_json.build_jwt_assertion(&[]).unwrap_err();
    assert!(matches!(err, GoogleAuthError::InvalidKey(ref msg) if msg.contains("RSA")));

    let explicit = ServiceAccountKey::with_assertion_key(
        CLIENT_EMAIL,
        TOKEN_URI,
        None,
        AssertionKey::RsaPem("not-a-pem".to_string()),
    );
    assert!(matches!(
        explicit.build_jwt_assertion(&[]),
        Err(GoogleAuthError::InvalidKey(_))
    ));
}

#[test]
fn debug_output_never_contains_key_material() {
    let key = ServiceAccountKey::from_json_str(
        &json!({ "client_email": CLIENT_EMAIL, "private_key": "very-secret-pem" }).to_string(),
    )
    .unwrap();
    let rendered = format!("{key:?}");
    assert!(rendered.contains(CLIENT_EMAIL));
    assert!(!rendered.contains("very-secret-pem"));

    let token = AccessToken::from("ya29.synthetic-secret".to_string());
    assert_eq!(token.as_str(), "ya29.synthetic-secret");
    assert_eq!(format!("{token:?}"), "AccessToken([REDACTED])");
    assert_eq!(AccessToken::from("a"), AccessToken::from("a".to_string()));
}

#[test]
fn scope_constructors_and_conversions() {
    assert_eq!(OAuthScope::sheets().as_str(), SHEETS_SCOPE);
    assert_eq!(
        OAuthScope::sheets_readonly().as_str(),
        SHEETS_READONLY_SCOPE
    );
    assert_eq!(OAuthScope::webmasters().as_str(), WEBMASTERS_SCOPE);
    assert_eq!(
        OAuthScope::webmasters_readonly().as_ref(),
        WEBMASTERS_READONLY_SCOPE
    );
    assert_eq!(OAuthScope::from("custom").to_string(), "custom");
    assert_eq!(
        OAuthScope::from("custom".to_string()),
        OAuthScope::from("custom")
    );
}

#[tokio::test]
async fn exchange_token_posts_jwt_bearer_grant_and_parses_the_token() {
    let server = MockServer::start().await;
    let token_uri = format!("{}/token", server.uri());
    Mock::given(method("POST"))
        .and(path("/token"))
        .and(header("content-type", "application/x-www-form-urlencoded"))
        .and(body_string_contains(
            "grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer",
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "tok-1",
            "expires_in": 1800,
            "token_type": "Bearer"
        })))
        .expect(1)
        .mount(&server)
        .await;

    let secret = random_secret();
    let key = hs256_key(&token_uri, &secret);
    let http = reqwest::Client::new();
    let issued = key
        .exchange_token(&http, &[OAuthScope::webmasters_readonly()])
        .await
        .unwrap();
    assert_eq!(issued.access_token.as_str(), "tok-1");
    assert_eq!(issued.expires_in, Duration::from_secs(1800));
    assert!(!format!("{issued:?}").contains("tok-1"));

    let requests = server.received_requests().await.unwrap();
    let form: Vec<(String, String)> = url::form_urlencoded::parse(&requests[0].body)
        .into_owned()
        .collect();
    let assertion = &form.iter().find(|(name, _)| name == "assertion").unwrap().1;
    let claims = decode_claims(assertion, &secret, &token_uri);
    assert_eq!(claims["scope"], WEBMASTERS_READONLY_SCOPE);
}

#[tokio::test]
async fn exchange_token_defaults_missing_expiry_to_one_hour() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "access_token": "tok-default" })),
        )
        .mount(&server)
        .await;
    let key = hs256_key(&format!("{}/token", server.uri()), &random_secret());
    let issued = key
        .exchange_token(&reqwest::Client::new(), &[])
        .await
        .unwrap();
    assert_eq!(issued.expires_in, Duration::from_secs(3600));
}

#[tokio::test]
async fn exchange_token_maps_oauth_error_bodies() {
    let cases = [
        (
            json!({ "error": "invalid_grant", "error_description": "Invalid JWT Signature." })
                .to_string(),
            "invalid_grant: Invalid JWT Signature.",
        ),
        (
            json!({ "error": "invalid_client" }).to_string(),
            "invalid_client",
        ),
        ("upstream unavailable".to_string(), "upstream unavailable"),
    ];
    for (body, expected) in cases {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(400).set_body_string(body))
            .mount(&server)
            .await;
        let key = hs256_key(&format!("{}/token", server.uri()), &random_secret());
        let err = key
            .exchange_token(&reqwest::Client::new(), &[])
            .await
            .unwrap_err();
        match err {
            GoogleAuthError::TokenExchange {
                status,
                ref message,
            } => {
                assert_eq!(status, 400);
                assert_eq!(message, expected);
            }
            other => panic!("unexpected error: {other:?}"),
        }
        assert!(err.to_string().contains("HTTP 400"));
    }
}

#[tokio::test]
async fn exchange_token_rejects_malformed_token_json() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_string("not-json"))
        .mount(&server)
        .await;
    let key = hs256_key(&format!("{}/token", server.uri()), &random_secret());
    let err = key
        .exchange_token(&reqwest::Client::new(), &[])
        .await
        .unwrap_err();
    assert!(matches!(err, GoogleAuthError::InvalidTokenResponse(_)));
    assert!(err.to_string().contains("invalid token response"));
}

#[tokio::test]
async fn exchange_token_reports_signing_and_transport_errors() {
    let bad_pem = ServiceAccountKey::with_assertion_key(
        CLIENT_EMAIL,
        "http://127.0.0.1:1/token",
        None,
        AssertionKey::RsaPem("not-a-pem".to_string()),
    );
    let http = reqwest::Client::new();
    assert!(matches!(
        bad_pem.exchange_token(&http, &[]).await,
        Err(GoogleAuthError::InvalidKey(_))
    ));

    let unreachable = hs256_key("http://127.0.0.1:1/token", &random_secret());
    let err = unreachable.exchange_token(&http, &[]).await.unwrap_err();
    assert!(matches!(err, GoogleAuthError::Http(_)));
    assert!(err.to_string().contains("HTTP transport error"));
}

#[test]
fn jwt_errors_convert_and_display() {
    let jwt_error = jsonwebtoken::encode(
        &jsonwebtoken::Header::new(Algorithm::RS256),
        &json!({ "sub": "acme" }),
        &jsonwebtoken::EncodingKey::from_secret(b"not-rsa").unwrap(),
    )
    .unwrap_err();
    let err = GoogleAuthError::from(jwt_error);
    assert!(err.to_string().contains("JWT signing error"));

    let empty_hs256 = hs256_key("https://oauth2.googleapis.com/token", &[]);
    let key_err = empty_hs256
        .build_jwt_assertion(&[OAuthScope::webmasters_readonly()])
        .unwrap_err();
    assert!(matches!(key_err, GoogleAuthError::InvalidKey(ref msg) if msg.contains("HS256")));
}
