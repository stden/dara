#![cfg(feature = "email-resend")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use dara_notify::{
    ChannelName, EmailBody, EmailMessage, EmailNotifier, EmailTransport, Mailbox, Notification,
    Notifier, NotifyError, ResendApiKey, ResendConfig, ResendTransport,
};
use serde_json::json;
use wiremock::{
    matchers::{body_json, header, method, path},
    Mock, MockServer, ResponseTemplate,
};

fn mailbox(raw: &str) -> Mailbox {
    raw.parse().unwrap()
}

fn transport(base: &str) -> ResendTransport {
    let key = ResendApiKey::try_new(" re_synthetic_key ").unwrap();
    let config = ResendConfig::try_new(key)
        .unwrap()
        .with_api_base(&format!("{base}/"))
        .unwrap()
        .with_timeout(Duration::from_secs(5));
    ResendTransport::try_new(config).unwrap()
}

fn welcome() -> EmailMessage {
    EmailMessage::try_new(
        mailbox("Acme Corp <noreply@example.com>"),
        vec![
            mailbox("alice@example.org"),
            mailbox("Bob <bob@example.org>"),
        ],
        "Welcome to Acme",
        EmailBody::TextAndHtml {
            text: "Hello Alice".to_string(),
            html: "<p>Hello Alice</p>".to_string(),
        },
    )
    .unwrap()
    .with_reply_to(mailbox("support@example.com"))
}

#[test]
fn resend_config_validates_key_and_base_url() {
    assert!(ResendApiKey::try_new("").is_err());
    assert!(ResendApiKey::try_new("re key").is_err());
    let key = ResendApiKey::try_new("re_synthetic_key").unwrap();
    assert_eq!(key.as_str(), "re_synthetic_key");
    assert_eq!(format!("{key:?}"), "ResendApiKey([REDACTED])");

    let config = ResendConfig::try_new(key).unwrap();
    assert_eq!(config.api_base.as_str(), "https://api.resend.com/");
    assert_eq!(config.timeout, Duration::from_secs(10));
    assert!(!format!("{config:?}").contains("re_synthetic_key"));
    assert!(config.with_api_base("not a url").is_err());
}

#[tokio::test]
async fn resend_transport_posts_the_message_as_json() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/emails"))
        .and(header("authorization", "Bearer re_synthetic_key"))
        .and(body_json(json!({
            "from": "Acme Corp <noreply@example.com>",
            "to": ["alice@example.org", "Bob <bob@example.org>"],
            "subject": "Welcome to Acme",
            "text": "Hello Alice",
            "html": "<p>Hello Alice</p>",
            "reply_to": "support@example.com",
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "id": "synthetic-id" })))
        .expect(1)
        .mount(&server)
        .await;
    transport(&server.uri())
        .send_email(&welcome())
        .await
        .unwrap();
}

#[tokio::test]
async fn resend_transport_omits_absent_parts_and_works_as_a_notifier() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/emails"))
        .and(body_json(json!({
            "from": "alerts@example.com",
            "to": ["oncall@example.com"],
            "subject": "[critical] Database down",
            "text": "Primary is unreachable.",
        })))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;
    let notifier = EmailNotifier::try_new(
        ChannelName::try_new("email").unwrap(),
        transport(&server.uri()),
        mailbox("alerts@example.com"),
        vec![mailbox("oncall@example.com")],
    )
    .unwrap();
    let alert = Notification::new("Database down", "Primary is unreachable.")
        .with_severity(dara_notify::Severity::Critical);
    notifier.send(&alert).await.unwrap();
}

#[tokio::test]
async fn resend_transport_maps_http_failures() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/emails"))
        .respond_with(ResponseTemplate::new(422).set_body_string("invalid from"))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/emails"))
        .respond_with(ResponseTemplate::new(429))
        .mount(&server)
        .await;

    let resend = transport(&server.uri());
    match resend.send_email(&welcome()).await.unwrap_err() {
        err @ NotifyError::RemoteStatus { .. } => {
            assert!(!err.is_retryable());
            assert_eq!(
                err.to_string(),
                "remote channel 'resend' returned HTTP 422: invalid from"
            );
        }
        other => panic!("unexpected error {other:?}"),
    }
    assert!(resend
        .send_email(&welcome())
        .await
        .unwrap_err()
        .is_retryable());

    let unreachable = transport("http://127.0.0.1:9");
    let err = unreachable.send_email(&welcome()).await.unwrap_err();
    assert!(matches!(err, NotifyError::Http(_)));
    assert!(err.is_retryable());

    let custom_client = ResendTransport::with_http_client(
        ResendConfig::try_new(ResendApiKey::try_new("re_other").unwrap()).unwrap(),
        reqwest::Client::new(),
    );
    assert!(format!("{custom_client:?}").contains("ResendTransport"));
}
