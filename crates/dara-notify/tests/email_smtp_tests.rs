#![cfg(feature = "email-smtp")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use dara_notify::{
    ChannelName, EmailBody, EmailMessage, EmailNotifier, EmailTransport, Mailbox, Notification,
    Notifier, NotifyError, SmtpConfig, SmtpCredentials, SmtpSecurity, SmtpTransport,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    task::JoinHandle,
};

fn mailbox(raw: &str) -> Mailbox {
    raw.parse().unwrap()
}

/// Minimal scripted SMTP server: serves one session and returns the received transcript.
async fn fake_smtp(greeting: &'static str, rcpt_reply: &'static str) -> (u16, JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let session = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let (read, mut write) = stream.into_split();
        let mut lines = BufReader::new(read).lines();
        let mut transcript = String::new();
        write.write_all(greeting.as_bytes()).await.unwrap();
        let mut in_data = false;
        while let Ok(Some(line)) = lines.next_line().await {
            transcript.push_str(&line);
            transcript.push('\n');
            let command = line.to_ascii_uppercase();
            let reply = if in_data {
                if line != "." {
                    continue;
                }
                in_data = false;
                "250 queued\r\n"
            } else if command.starts_with("EHLO") || command.starts_with("HELO") {
                "250 localhost\r\n"
            } else if command.starts_with("MAIL") {
                "250 sender ok\r\n"
            } else if command.starts_with("RCPT") {
                rcpt_reply
            } else if command.starts_with("DATA") {
                in_data = true;
                "354 end with .\r\n"
            } else if command.starts_with("QUIT") {
                let _ = write.write_all(b"221 bye\r\n").await;
                break;
            } else {
                "250 ok\r\n"
            };
            if write.write_all(reply.as_bytes()).await.is_err() {
                break;
            }
        }
        transcript
    });
    (port, session)
}

fn plaintext(port: u16) -> SmtpTransport {
    let config = SmtpConfig::try_new("127.0.0.1")
        .unwrap()
        .with_security(SmtpSecurity::Plaintext)
        .with_port(port)
        .with_timeout(Duration::from_secs(5));
    SmtpTransport::try_new(config).unwrap()
}

fn welcome() -> EmailMessage {
    EmailMessage::try_new(
        mailbox("Acme Corp <noreply@example.com>"),
        vec![mailbox("alice@example.org"), mailbox("bob@example.org")],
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
fn smtp_config_defaults_and_validation() {
    let config = SmtpConfig::try_new(" smtp.example.com ").unwrap();
    assert_eq!(config.host, "smtp.example.com");
    assert_eq!(config.port, 587);
    assert_eq!(config.security, SmtpSecurity::StartTls);
    assert!(config.credentials.is_none());
    assert_eq!(config.timeout, Duration::from_secs(10));

    assert_eq!(
        config.clone().with_security(SmtpSecurity::ImplicitTls).port,
        465
    );
    assert_eq!(
        config.clone().with_security(SmtpSecurity::Plaintext).port,
        25
    );
    assert_eq!(
        config
            .clone()
            .with_security(SmtpSecurity::ImplicitTls)
            .with_port(2465)
            .port,
        2465
    );
    assert!(SmtpConfig::try_new("").is_err());
    assert!(SmtpConfig::try_new("smtp example.com").is_err());
    assert!(SmtpConfig::try_new("smtp.example.com\n").is_ok());
    assert!(SmtpConfig::try_new("smtp.example\u{7}.com").is_err());

    assert!(SmtpCredentials::try_new("", "secret").is_err());
    assert!(SmtpCredentials::try_new("alice", "").is_err());
    let credentials = SmtpCredentials::try_new("alice", "synthetic-password").unwrap();
    assert_eq!(credentials.username(), "alice");
    let debug = format!("{credentials:?}");
    assert!(debug.contains("alice") && !debug.contains("synthetic-password"));

    // TLS transports with credentials build without touching the network.
    for security in [SmtpSecurity::StartTls, SmtpSecurity::ImplicitTls] {
        let secured = config
            .clone()
            .with_security(security)
            .with_credentials(credentials.clone());
        assert!(SmtpTransport::try_new(secured).is_ok());
    }
    // Passwords never travel over an unencrypted connection.
    let leaky = config
        .clone()
        .with_security(SmtpSecurity::Plaintext)
        .with_credentials(credentials);
    assert!(SmtpTransport::try_new(leaky).is_err());
}

#[tokio::test]
async fn smtp_transport_delivers_multipart_mail() {
    let (port, session) = fake_smtp("220 localhost ESMTP\r\n", "250 recipient ok\r\n").await;
    plaintext(port).send_email(&welcome()).await.unwrap();
    let transcript = session.await.unwrap();
    assert!(transcript.contains("MAIL FROM:<noreply@example.com>"));
    assert!(transcript.contains("RCPT TO:<alice@example.org>"));
    assert!(transcript.contains("RCPT TO:<bob@example.org>"));
    assert!(transcript.contains("From: \"Acme Corp\" <noreply@example.com>"));
    assert!(transcript.contains("Reply-To: support@example.com"));
    assert!(transcript.contains("Subject: Welcome to Acme"));
    assert!(transcript.contains("multipart/alternative"));
    assert!(transcript.contains("<p>Hello Alice</p>"));
}

#[tokio::test]
async fn smtp_transport_sends_single_part_bodies_through_the_notifier() {
    for (body, content_type) in [
        (EmailBody::Text("plain body".to_string()), "text/plain"),
        (EmailBody::Html("<b>html body</b>".to_string()), "text/html"),
    ] {
        let (port, session) = fake_smtp("220 localhost ESMTP\r\n", "250 ok\r\n").await;
        let message = EmailMessage::try_new(
            mailbox("noreply@example.com"),
            vec![mailbox("alice@example.org")],
            "Single part",
            body,
        )
        .unwrap();
        plaintext(port).send_email(&message).await.unwrap();
        let transcript = session.await.unwrap();
        assert!(transcript.contains(content_type), "{transcript}");
    }

    let (port, session) = fake_smtp("220 localhost ESMTP\r\n", "250 ok\r\n").await;
    let notifier = EmailNotifier::try_new(
        ChannelName::try_new("email").unwrap(),
        plaintext(port),
        mailbox("alerts@example.com"),
        vec![mailbox("oncall@example.com")],
    )
    .unwrap();
    notifier
        .send(&Notification::new("Backup finished", "All volumes copied."))
        .await
        .unwrap();
    assert!(session
        .await
        .unwrap()
        .contains("Subject: [info] Backup finished"));
}

#[tokio::test]
async fn smtp_transport_classifies_failures() {
    let (port, _session) = fake_smtp("220 localhost ESMTP\r\n", "550 no such user\r\n").await;
    let err = plaintext(port).send_email(&welcome()).await.unwrap_err();
    assert!(matches!(err, NotifyError::Transport { .. }));
    assert!(!err.is_retryable(), "{err}");
    assert!(err
        .to_string()
        .starts_with("email transport 'smtp' failed:"));

    let (port, _session) = fake_smtp("220 localhost ESMTP\r\n", "451 try again later\r\n").await;
    assert!(plaintext(port)
        .send_email(&welcome())
        .await
        .unwrap_err()
        .is_retryable());

    let (port, _session) = fake_smtp("garbage greeting\r\n", "250 ok\r\n").await;
    assert!(!plaintext(port)
        .send_email(&welcome())
        .await
        .unwrap_err()
        .is_retryable());

    // The fake server offers no STARTTLS, so a STARTTLS transport refuses to continue.
    let (port, _session) = fake_smtp("220 localhost ESMTP\r\n", "250 ok\r\n").await;
    let starttls = SmtpConfig::try_new("127.0.0.1").unwrap().with_port(port);
    let err = SmtpTransport::try_new(starttls)
        .unwrap()
        .send_email(&welcome())
        .await
        .unwrap_err();
    assert!(!err.is_retryable(), "{err}");

    // Implicit TLS against a plaintext greeting fails the handshake, a connection-level error.
    let (port, _session) = fake_smtp("220 localhost ESMTP\r\n", "250 ok\r\n").await;
    let implicit = SmtpConfig::try_new("127.0.0.1")
        .unwrap()
        .with_security(SmtpSecurity::ImplicitTls)
        .with_port(port);
    let err = SmtpTransport::try_new(implicit)
        .unwrap()
        .send_email(&welcome())
        .await
        .unwrap_err();
    assert!(err.is_retryable(), "{err}");

    // Nobody listens: connection failures are retryable.
    let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = closed.local_addr().unwrap().port();
    drop(closed);
    assert!(plaintext(port)
        .send_email(&welcome())
        .await
        .unwrap_err()
        .is_retryable());
}
