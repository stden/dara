#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use dara_notify::{
    ChannelName, EmailAddress, Notification, Notifier, NotifyError, ResendApiKey, ResendConfig,
    ResendNotifier, Severity,
};
use serde_json::Value;
use wiremock::{
    matchers::{header, method, path},
    Mock, MockServer, ResponseTemplate,
};

#[test]
fn resend_types_validate_inputs_and_redact_api_key() {
    let key = ResendApiKey::try_new(" acme-notify-token-01 ").unwrap();
    assert_eq!(key.as_str(), "acme-notify-token-01");
    assert_eq!(format!("{key:?}"), "ResendApiKey([REDACTED])");
    assert!(ResendApiKey::try_new("   ").is_err());
    assert!(ResendApiKey::try_new("bad key").is_err());

    let from = EmailAddress::try_new("alerts@example.test").unwrap();
    assert_eq!(from.as_str(), "alerts@example.test");
    assert_eq!(from.to_string(), "alerts@example.test");
    assert!(EmailAddress::try_new("invalid").is_err());
    assert!(EmailAddress::try_new("@example.test").is_err());
    assert!(EmailAddress::try_new("bad @example.test").is_err());

    let ch = ChannelName::try_new("email-ops").unwrap();
    assert!(ResendConfig::try_new(ch.clone(), key.clone(), from.clone(), vec![]).is_err());

    let cfg = ResendConfig::try_new(ch, key, from.clone(), vec![from])
        .unwrap()
        .with_timeout(Duration::from_secs(5));
    assert_eq!(cfg.timeout, Duration::from_secs(5));
    assert!(cfg.clone().with_api_base("not-a-url").is_err());
    assert!(cfg.with_api_base("ftp://example.test").is_err());
}

#[tokio::test]
async fn resend_notifier_delivers_escaped_email_and_handles_errors() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path("/emails"))
        .and(header("authorization", "Bearer acme-test-token"))
        .respond_with(ResponseTemplate::new(200).set_body_string(r#"{"id":"em_1"}"#))
        .expect(1)
        .mount(&server)
        .await;

    let ch = ChannelName::try_new("resend").unwrap();
    let cfg = ResendConfig::try_new(
        ch.clone(),
        ResendApiKey::try_new("acme-test-token").unwrap(),
        EmailAddress::try_new("noreply@example.test").unwrap(),
        vec![EmailAddress::try_new("ops@example.test").unwrap()],
    )
    .unwrap()
    .with_api_base(&server.uri())
    .unwrap();

    let notifier = ResendNotifier::try_new(cfg.clone()).unwrap();
    assert_eq!(notifier.channel(), &ch);

    let msg = Notification::new("Deploy <prod>", "Line 1\nLine 2 & ok")
        .with_severity(Severity::Warning)
        .with_meta("env", "prod<1>");
    notifier.send(&msg).await.unwrap();

    let reqs = server.received_requests().await.unwrap();
    let body: Value = serde_json::from_slice(&reqs[0].body).unwrap();
    assert_eq!(body["from"], "noreply@example.test");
    assert_eq!(body["to"][0], "ops@example.test");
    assert_eq!(body["subject"], "[warning] Deploy <prod>");
    assert!(body["html"]
        .as_str()
        .unwrap()
        .contains("Deploy &lt;prod&gt;"));
    assert!(body["html"].as_str().unwrap().contains("prod&lt;1&gt;"));

    let err_server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/emails"))
        .respond_with(ResponseTemplate::new(429).set_body_string("rate limited"))
        .mount(&err_server)
        .await;
    let err_cfg = cfg.clone().with_api_base(&err_server.uri()).unwrap();
    let err_notifier = ResendNotifier::try_new(err_cfg).unwrap();
    let plain_msg = Notification::new("Ping", "No metadata");
    let err = err_notifier.send(&plain_msg).await.unwrap_err();
    assert!(matches!(err, NotifyError::RemoteStatus { status: 429, .. }));
    assert!(err.is_retryable());

    let unreachable_cfg = cfg.clone().with_api_base("http://127.0.0.1:1").unwrap();
    let unreachable_notifier = ResendNotifier::try_new(unreachable_cfg).unwrap();
    let transport_err = unreachable_notifier.send(&plain_msg).await.unwrap_err();
    assert!(transport_err.is_retryable());
}
