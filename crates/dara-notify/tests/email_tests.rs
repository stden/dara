#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use dara_notify::{
    ChannelName, EmailAddress, EmailBody, EmailMessage, EmailNotifier, EmailTransport, Mailbox,
    Notification, Notifier, NotifyError, NotifyFuture, Severity,
};

fn mailbox(raw: &str) -> Mailbox {
    raw.parse().unwrap()
}

#[test]
fn email_addresses_accept_dot_atoms_and_reject_malformed_input() {
    let address = EmailAddress::try_new("  alice.o'neil+news@mail.example.com ").unwrap();
    assert_eq!(address.as_str(), "alice.o'neil+news@mail.example.com");
    assert_eq!(address.local_part(), "alice.o'neil+news");
    assert_eq!(address.domain(), "mail.example.com");
    assert_eq!(address.to_string(), "alice.o'neil+news@mail.example.com");
    assert!(EmailAddress::try_new("bob@xn--caf-dma.example").is_ok());

    let long_local = format!("{}@example.com", "a".repeat(65));
    let long_label = format!("a@{}.example", "b".repeat(64));
    let long_total = format!("a@{}.example", vec!["c".repeat(60); 5].join("."));
    for bad in [
        "",
        "alice",
        "alice@",
        "@example.com",
        "alice@@example.com",
        "alice@example",
        "alice@example.123",
        "alice@-example.com",
        "alice@example-.com",
        "alice@exa_mple.com",
        "alice@example..com",
        ".alice@example.com",
        "alice.@example.com",
        "al..ice@example.com",
        "al ice@example.com",
        "al\"ice@example.com",
        "alice@example.com\r\nBcc: bob@example.com",
        "алиса@example.com",
        long_local.as_str(),
        long_label.as_str(),
        long_total.as_str(),
    ] {
        assert!(
            EmailAddress::try_new(bad).is_err(),
            "{bad:?} must be rejected"
        );
    }
}

#[test]
fn mailboxes_parse_validate_and_format_display_names() {
    let plain = mailbox("alice@example.com");
    assert_eq!(plain.name(), None);
    assert_eq!(plain.address().as_str(), "alice@example.com");
    assert_eq!(plain.to_string(), "alice@example.com");

    let named = mailbox(" Acme Support <support@example.com> ");
    assert_eq!(named.name(), Some("Acme Support"));
    assert_eq!(named.to_string(), "Acme Support <support@example.com>");

    let quoted = mailbox(r#""Acme, Inc. \"Ops\"" <ops@example.com>"#);
    assert_eq!(quoted.name(), Some(r#"Acme, Inc. "Ops""#));
    assert_eq!(
        quoted.to_string(),
        r#""Acme, Inc. \"Ops\"" <ops@example.com>"#
    );

    let empty_name = mailbox("<bob@example.com>");
    assert_eq!(empty_name.name(), None);

    let built = Mailbox::new(EmailAddress::try_new("bob@example.com").unwrap())
        .with_name("  Bob  ")
        .unwrap();
    assert_eq!(built.name(), Some("Bob"));

    let address = EmailAddress::try_new("bob@example.com").unwrap();
    assert!(Mailbox::new(address.clone()).with_name("   ").is_err());
    assert!(Mailbox::new(address).with_name("Bob\r\nBcc: x").is_err());
    assert!("Bob <not-an-address>".parse::<Mailbox>().is_err());
    assert!("not-an-address".parse::<Mailbox>().is_err());
}

#[test]
fn email_messages_validate_headers_bodies_and_recipients() {
    let from = mailbox("Acme <noreply@example.com>");
    let to = vec![
        mailbox("alice@example.com"),
        mailbox("Bob <bob@example.org>"),
    ];
    let message = EmailMessage::try_new(
        from.clone(),
        to.clone(),
        "  Welcome  ",
        EmailBody::TextAndHtml {
            text: "Hello".to_string(),
            html: "<p>Hello</p>".to_string(),
        },
    )
    .unwrap()
    .with_reply_to(mailbox("help@example.com"));
    assert_eq!(message.from(), &from);
    assert_eq!(message.to(), to.as_slice());
    assert_eq!(message.reply_to(), Some(&mailbox("help@example.com")));
    assert_eq!(message.subject(), "Welcome");
    assert_eq!(message.text(), Some("Hello"));
    assert_eq!(message.html(), Some("<p>Hello</p>"));

    let text_only = EmailBody::Text("plain".to_string());
    assert_eq!((text_only.text(), text_only.html()), (Some("plain"), None));
    let html_only = EmailBody::Html("<b>x</b>".to_string());
    assert_eq!(
        (html_only.text(), html_only.html()),
        (None, Some("<b>x</b>"))
    );

    let build = |to: Vec<Mailbox>, subject: &str, body: EmailBody| {
        EmailMessage::try_new(from.clone(), to, subject, body)
    };
    let text = || EmailBody::Text("body".to_string());
    assert!(build(vec![], "Hi", text()).is_err());
    assert!(build(vec![mailbox("a@example.com"); 51], "Hi", text()).is_err());
    assert!(build(vec![mailbox("a@example.com"); 50], "Hi", text()).is_ok());
    assert!(build(to.clone(), "   ", text()).is_err());
    assert!(build(to.clone(), "Hi\r\nBcc: x@example.com", text()).is_err());
    assert!(build(to.clone(), "Hi", EmailBody::Text(" \n ".to_string())).is_err());
    assert!(build(to.clone(), "Hi", EmailBody::Html(String::new())).is_err());
    assert!(build(
        to,
        "Hi",
        EmailBody::TextAndHtml {
            text: "ok".to_string(),
            html: " ".to_string(),
        }
    )
    .is_err());
}

#[derive(Default)]
struct RecordingTransport {
    sent: Mutex<Vec<EmailMessage>>,
}

impl EmailTransport for RecordingTransport {
    fn send_email<'a>(
        &'a self,
        message: &'a EmailMessage,
    ) -> NotifyFuture<'a, Result<(), NotifyError>> {
        Box::pin(async move {
            self.sent.lock().unwrap().push(message.clone());
            Ok(())
        })
    }
}

struct FailingTransport;

impl EmailTransport for FailingTransport {
    fn send_email<'a>(
        &'a self,
        _message: &'a EmailMessage,
    ) -> NotifyFuture<'a, Result<(), NotifyError>> {
        Box::pin(async {
            Err(NotifyError::Transport {
                channel: "stub".to_string(),
                message: "mailbox unavailable".to_string(),
                retryable: false,
            })
        })
    }
}

#[tokio::test]
async fn email_notifier_renders_notifications_as_plain_text_mail() {
    let channel = ChannelName::try_new("ops-email").unwrap();
    let notifier = EmailNotifier::try_new(
        channel.clone(),
        RecordingTransport::default(),
        mailbox("Acme Alerts <alerts@example.com>"),
        vec![mailbox("oncall@example.com")],
    )
    .unwrap()
    .with_reply_to(mailbox("ops@example.com"));
    assert_eq!(notifier.channel(), &channel);

    let alert = Notification::new("Disk\nalmost full", "Volume /data is at 91%.")
        .with_severity(Severity::Warning)
        .with_meta("host", "api.example.test")
        .with_meta("region", "eu-1");
    notifier.send(&alert).await.unwrap();
    notifier
        .send(&Notification::new("Heartbeat", ""))
        .await
        .unwrap();

    let sent = notifier.transport().sent.lock().unwrap().clone();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].subject(), "[warning] Disk almost full");
    assert_eq!(
        sent[0].text(),
        Some("Volume /data is at 91%.\n\nhost: api.example.test\nregion: eu-1")
    );
    assert_eq!(sent[0].html(), None);
    assert_eq!(sent[0].reply_to(), Some(&mailbox("ops@example.com")));
    assert_eq!(sent[0].to(), &[mailbox("oncall@example.com")]);
    // An empty body falls back to the subject line so the message stays valid.
    assert_eq!(sent[1].text(), Some("[info] Heartbeat"));

    let without_reply_to = EmailNotifier::try_new(
        channel.clone(),
        RecordingTransport::default(),
        mailbox("alerts@example.com"),
        vec![mailbox("oncall@example.com")],
    )
    .unwrap();
    assert_eq!(
        without_reply_to
            .render(&Notification::new("A", "B"))
            .reply_to(),
        None
    );

    assert!(EmailNotifier::try_new(
        channel.clone(),
        RecordingTransport::default(),
        mailbox("alerts@example.com"),
        vec![],
    )
    .is_err());

    let failing = EmailNotifier::try_new(
        channel,
        FailingTransport,
        mailbox("alerts@example.com"),
        vec![mailbox("oncall@example.com")],
    )
    .unwrap();
    let err = failing
        .send(&Notification::new("A", "B"))
        .await
        .unwrap_err();
    assert!(!err.is_retryable());
    assert_eq!(
        err.to_string(),
        "email transport 'stub' failed: mailbox unavailable"
    );
    let retryable = NotifyError::Transport {
        channel: "stub".to_string(),
        message: "try later".to_string(),
        retryable: true,
    };
    assert!(retryable.is_retryable());
}

#[test]
fn email_notifier_is_usable_as_a_shared_notifier() {
    let notifier: Arc<dyn Notifier> = Arc::new(
        EmailNotifier::try_new(
            ChannelName::try_new("email").unwrap(),
            RecordingTransport::default(),
            mailbox("alerts@example.com"),
            vec![mailbox("oncall@example.com")],
        )
        .unwrap(),
    );
    assert_eq!(notifier.channel().as_str(), "email");
}
