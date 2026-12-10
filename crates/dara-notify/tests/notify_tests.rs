#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{sync::Arc, time::Duration};

use dara_notify::{
    escape_html, hmac_sha256_hex, split_chunks, ChannelName, FanoutDispatcher, InMemoryNotifier,
    Notification, Notifier, NotifyError, NotifyFuture, Severity, TelegramBotToken, TelegramChatId,
    TelegramConfig, TelegramNotifier, TelegramParseMode, WebhookAuth, WebhookConfig,
    WebhookNotifier, WebhookSecret,
};
use wiremock::{
    matchers::{body_string_contains, header, method, path},
    Mock, MockServer, ResponseTemplate,
};

struct SlowBlockingNotifier {
    channel: ChannelName,
    gate: Arc<tokio::sync::Notify>,
    done: Arc<tokio::sync::Notify>,
}

impl Notifier for SlowBlockingNotifier {
    fn channel(&self) -> &ChannelName {
        &self.channel
    }

    fn send<'a>(&'a self, _msg: &'a Notification) -> NotifyFuture<'a, Result<(), NotifyError>> {
        Box::pin(async move {
            self.gate.notified().await;
            self.done.notify_one();
            Ok(())
        })
    }
}

struct SignalingNotifier<N> {
    inner: Arc<N>,
    done: Arc<tokio::sync::Notify>,
}

impl<N: Notifier> Notifier for SignalingNotifier<N> {
    fn channel(&self) -> &ChannelName {
        self.inner.channel()
    }

    fn send<'a>(&'a self, msg: &'a Notification) -> NotifyFuture<'a, Result<(), NotifyError>> {
        Box::pin(async move {
            let res = self.inner.send(msg).await;
            self.done.notify_one();
            res
        })
    }
}

struct PanickingNotifier {
    channel: ChannelName,
}

impl Notifier for PanickingNotifier {
    fn channel(&self) -> &ChannelName {
        &self.channel
    }

    fn send<'a>(&'a self, _msg: &'a Notification) -> NotifyFuture<'a, Result<(), NotifyError>> {
        Box::pin(async move { panic!("injected notifier task panic") })
    }
}

#[test]
fn message_models_html_escape_chunks_and_hmac_vectors_work() {
    assert_eq!(Severity::default().as_str(), "info");
    assert_eq!(Severity::Warning.to_string(), "warning");
    assert_eq!(Severity::Critical.as_str(), "critical");

    assert!(ChannelName::try_new("   ").is_err());
    assert!(ChannelName::try_new("bad\nchan").is_err());
    let ch = ChannelName::try_new("ops").unwrap();
    assert_eq!(ch.as_str(), "ops");
    assert_eq!(ch.as_ref(), "ops");
    assert_eq!(ch.to_string(), "ops");

    assert!(TelegramBotToken::try_new("bad token").is_err());
    let tok = TelegramBotToken::try_new("123:synthetic-token").unwrap();
    assert!(!format!("{tok:?}").contains("123:synthetic-token"));

    assert!(TelegramChatId::try_new("\n").is_err());
    let cid = TelegramChatId::try_new("1001").unwrap();
    assert_eq!(cid.to_string(), "1001");

    assert!(WebhookSecret::try_new("  ").is_err());
    let sec = WebhookSecret::try_new("secret-key").unwrap();
    assert!(!format!("{sec:?}").contains("secret-key"));

    assert_eq!(
        escape_html("<script>& \"Acme\" >"),
        "&lt;script&gt;&amp; \"Acme\" &gt;"
    );

    // Split chunks both along newline and hard boundary
    assert_eq!(split_chunks("short", 100), vec!["short"]);
    let nl_text = "alpha beta\ngamma delta\nepsilon";
    let chunks_nl = split_chunks(nl_text, 14);
    assert!(chunks_nl.len() >= 2);
    let solid = "abcdefghij".to_string();
    assert_eq!(split_chunks(&solid, 4), vec!["abcd", "efgh", "ij"]);

    // RFC 4231 test vector 1: key = 0x0b * 20, data = "Hi There"
    let rfc_key = [0x0bu8; 20];
    assert_eq!(
        hmac_sha256_hex(&rfc_key, b"Hi There"),
        "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
    );
    // Long key (> 64 bytes) hashes key first per RFC 2104
    let long_key = [0xaau8; 80];
    assert_eq!(hmac_sha256_hex(&long_key, b"Test").len(), 64);

    assert!(!NotifyError::InvalidConfig("x".into()).is_retryable());
    let ser_err: NotifyError = serde_json::from_str::<Notification>("invalid")
        .unwrap_err()
        .into();
    assert!(!ser_err.is_retryable());
    assert!(!NotifyError::TaskPanicked("boom".into()).is_retryable());
    assert!(NotifyError::RemoteStatus {
        channel: "w".into(),
        status: 429,
        body: String::new()
    }
    .is_retryable());
    assert!(NotifyError::RemoteStatus {
        channel: "w".into(),
        status: 502,
        body: String::new()
    }
    .is_retryable());
    assert!(!NotifyError::RemoteStatus {
        channel: "w".into(),
        status: 400,
        body: String::new()
    }
    .is_retryable());
}

#[tokio::test]
async fn telegram_webhook_and_fanout_dispatcher_deliver_retry_and_handle_errors() {
    let server = MockServer::start().await;
    let tg_chan = ChannelName::try_new("tg-alerts").unwrap();
    let tok = TelegramBotToken::try_new("123:abc").unwrap();
    let c1 = TelegramChatId::try_new("1001").unwrap();
    let c2 = TelegramChatId::try_new("1002").unwrap();

    assert!(TelegramConfig::try_new(tg_chan.clone(), tok.clone(), vec![]).is_err());
    assert!(
        TelegramConfig::try_new(tg_chan.clone(), tok.clone(), vec![c1.clone()])
            .unwrap()
            .with_api_base("not a url")
            .is_err()
    );

    let tg_cfg = TelegramConfig::try_new(tg_chan.clone(), tok.clone(), vec![c1.clone(), c2])
        .unwrap()
        .with_api_base(&server.uri())
        .unwrap()
        .with_max_message_chars(120);
    let tg = Arc::new(TelegramNotifier::try_new(tg_cfg).unwrap());
    assert_eq!(tg.channel(), &tg_chan);

    Mock::given(method("POST"))
        .and(path("/bot123:abc/sendMessage"))
        .and(body_string_contains("&lt;Alice&gt;"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": true })))
        .mount(&server)
        .await;

    let msg = Notification::new("Lead <Alice>", "Submitted pricing form & question")
        .with_severity(Severity::Warning)
        .with_meta("env", "staging");
    tg.send(&msg).await.unwrap();

    // Plain parse mode + HTTP 500 error
    Mock::given(method("POST"))
        .and(path("/bot123:plain/sendMessage"))
        .and(body_string_contains("No Meta"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": true })))
        .mount(&server)
        .await;
    let plain_cfg = TelegramConfig::try_new(
        ChannelName::try_new("tg-plain").unwrap(),
        TelegramBotToken::try_new("123:plain").unwrap(),
        vec![c1.clone()],
    )
    .unwrap()
    .with_api_base(&server.uri())
    .unwrap()
    .with_parse_mode(TelegramParseMode::Plain);
    let tg_plain = TelegramNotifier::try_new(plain_cfg).unwrap();
    assert!(tg_plain
        .render_message(&msg)
        .contains("[warning] Lead <Alice>"));
    let plain_no_meta = Notification::new("No Meta", "Plain body");
    assert!(tg_plain
        .render_message(&plain_no_meta)
        .contains("[info] No Meta"));
    tg_plain.send(&plain_no_meta).await.unwrap();

    let err_srv = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/bot123:abc/sendMessage"))
        .respond_with(ResponseTemplate::new(500).set_body_string("tg down"))
        .mount(&err_srv)
        .await;
    let tg_err_cfg = TelegramConfig::try_new(tg_chan, tok, vec![c1])
        .unwrap()
        .with_api_base(&err_srv.uri())
        .unwrap();
    let tg_err = TelegramNotifier::try_new(tg_err_cfg).unwrap();
    assert!(matches!(
        tg_err.send(&msg).await,
        Err(NotifyError::RemoteStatus { status: 500, .. })
    ));

    // Webhook invalid configs & HTTP auth variants (None, Bearer, HMAC-SHA256, 4xx, dead port)
    let wh_chan = ChannelName::try_new("ops-hook").unwrap();
    assert!(WebhookConfig::try_new(wh_chan.clone(), "bad url").is_err());
    assert!(WebhookConfig::try_new(wh_chan.clone(), "ftp://example.com/hook").is_err());

    Mock::given(method("POST"))
        .and(path("/hmac"))
        .and(header(
            "x-signature-256",
            format!(
                "sha256={}",
                hmac_sha256_hex(b"hook-sec", &serde_json::to_vec(&msg).unwrap())
            ),
        ))
        .respond_with(ResponseTemplate::new(204))
        .mount(&server)
        .await;
    let hmac_cfg = WebhookConfig::try_new(wh_chan.clone(), &format!("{}/hmac", server.uri()))
        .unwrap()
        .with_auth(WebhookAuth::HmacSha256 {
            header_name: "x-signature-256".to_string(),
            secret: WebhookSecret::try_new("hook-sec").unwrap(),
        });
    let wh_hmac = Arc::new(WebhookNotifier::try_new(hmac_cfg).unwrap());
    assert_eq!(wh_hmac.channel(), &wh_chan);

    Mock::given(method("POST"))
        .and(path("/bearer"))
        .and(header("authorization", "Bearer bearer-sec"))
        .respond_with(ResponseTemplate::new(202))
        .mount(&server)
        .await;
    let bearer_cfg = WebhookConfig::try_new(
        ChannelName::try_new("bearer-hook").unwrap(),
        &format!("{}/bearer", server.uri()),
    )
    .unwrap()
    .with_auth(WebhookAuth::Bearer(
        WebhookSecret::try_new("bearer-sec").unwrap(),
    ));
    let wh_bearer = Arc::new(WebhookNotifier::try_new(bearer_cfg).unwrap());
    wh_bearer.send(&msg).await.unwrap();

    Mock::given(method("POST"))
        .and(path("/fail"))
        .respond_with(ResponseTemplate::new(400).set_body_string("bad payload"))
        .mount(&server)
        .await;
    let fail_cfg = WebhookConfig::try_new(
        ChannelName::try_new("fail-hook").unwrap(),
        &format!("{}/fail", server.uri()),
    )
    .unwrap();
    let wh_fail = WebhookNotifier::try_new(fail_cfg).unwrap();
    assert!(matches!(
        wh_fail.send(&msg).await,
        Err(NotifyError::RemoteStatus { status: 400, .. })
    ));

    // Dead TCP port exercises reqwest::Error -> is_retryable()
    let unused_port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let dead_tg_cfg = TelegramConfig::try_new(
        ChannelName::try_new("dead-tg").unwrap(),
        TelegramBotToken::try_new("123:dead").unwrap(),
        vec![TelegramChatId::try_new("1001").unwrap()],
    )
    .unwrap()
    .with_api_base(&format!("http://127.0.0.1:{unused_port}"))
    .unwrap();
    assert!(TelegramNotifier::try_new(dead_tg_cfg)
        .unwrap()
        .send(&msg)
        .await
        .unwrap_err()
        .is_retryable());

    let dead_cfg = WebhookConfig::try_new(
        ChannelName::try_new("dead-hook").unwrap(),
        &format!("http://127.0.0.1:{unused_port}/hook"),
    )
    .unwrap();
    let wh_dead = WebhookNotifier::try_new(dead_cfg).unwrap();
    let net_err = wh_dead.send(&msg).await.unwrap_err();
    assert!(net_err.is_retryable());

    // FanoutDispatcher: concurrent dispatch + retries + non-retryable failure + background saturation
    let ok_mem = Arc::new(InMemoryNotifier::new(
        ChannelName::try_new("mem-ok").unwrap(),
    ));
    let retry_mem = Arc::new(InMemoryNotifier::fail_first_n(
        ChannelName::try_new("mem-retry").unwrap(),
        1,
        503,
    ));
    let hard_fail_mem = Arc::new(InMemoryNotifier::fail_first_n(
        ChannelName::try_new("mem-400").unwrap(),
        2,
        400,
    ));

    let dispatcher = FanoutDispatcher::new(vec![
        ok_mem.clone(),
        retry_mem.clone(),
        hard_fail_mem,
        wh_hmac.clone(),
        tg,
    ])
    .with_max_in_flight(8)
    .with_retries(2, Duration::from_millis(2));

    let outcomes = dispatcher.dispatch_all(&msg).await;
    assert_eq!(outcomes.len(), 5);
    assert!(outcomes[0].result.is_ok());
    assert!(outcomes[1].result.is_ok());
    assert!(outcomes[2].result.is_err());
    assert!(outcomes[3].result.is_ok());
    assert!(outcomes[4].result.is_ok());
    assert_eq!(ok_mem.recorded().len(), 1);
    assert_eq!(retry_mem.recorded().len(), 1);
    assert!(!format!("{dispatcher:?}").is_empty());
    assert!(!format!("{ok_mem:?}").is_empty());

    // Zero-delay retry path + panicking task JoinError handling in dispatch_all
    let zero_retry = Arc::new(InMemoryNotifier::fail_first_n(
        ChannelName::try_new("zero-delay").unwrap(),
        1,
        429,
    ));
    let panic_notifier = Arc::new(PanickingNotifier {
        channel: ChannelName::try_new("panic-ch").unwrap(),
    });
    let panicking_disp = FanoutDispatcher::new(vec![zero_retry.clone(), panic_notifier])
        .with_retries(1, Duration::ZERO);
    let panic_outcomes = panicking_disp.dispatch_all(&msg).await;
    assert!(panic_outcomes[0].result.is_ok());
    assert!(panic_outcomes[1].result.is_err());

    // Background fire-and-forget dispatch + semaphore saturation (with active tracing subscriber)
    struct VisitAll;
    impl tracing::field::Visit for VisitAll {
        fn record_debug(&mut self, _field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            let _ = format!("{value:?}");
        }
    }
    struct TraceAll;
    impl tracing::Subscriber for TraceAll {
        fn register_callsite(
            &self,
            _metadata: &'static tracing::Metadata<'static>,
        ) -> tracing::subscriber::Interest {
            tracing::subscriber::Interest::sometimes()
        }
        fn max_level_hint(&self) -> Option<tracing::level_filters::LevelFilter> {
            Some(tracing::level_filters::LevelFilter::TRACE)
        }
        fn enabled(&self, _metadata: &tracing::Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _span: &tracing::span::Id, values: &tracing::span::Record<'_>) {
            values.record(&mut VisitAll);
        }
        fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            event.record(&mut VisitAll);
        }
        fn enter(&self, _span: &tracing::span::Id) {}
        fn exit(&self, _span: &tracing::span::Id) {}
    }
    struct NoopLog;
    impl tracing::log::Log for NoopLog {
        fn enabled(&self, _metadata: &tracing::log::Metadata<'_>) -> bool {
            true
        }
        fn log(&self, record: &tracing::log::Record<'_>) {
            let _ = record.args().to_string();
        }
        fn flush(&self) {}
    }
    static NOOP_LOG: NoopLog = NoopLog;

    for use_tracing in [false, true] {
        if use_tracing {
            let _ = tracing::subscriber::set_global_default(TraceAll);
        } else {
            let _ = tracing::log::set_logger(&NOOP_LOG);
            tracing::log::set_max_level(tracing::log::LevelFilter::Trace);
        }

        let gate = Arc::new(tokio::sync::Notify::new());
        let slow_done = Arc::new(tokio::sync::Notify::new());
        let slow = Arc::new(SlowBlockingNotifier {
            channel: ChannelName::try_new("slow").unwrap(),
            gate: gate.clone(),
            done: slow_done.clone(),
        });
        let sat_dispatcher =
            FanoutDispatcher::new(vec![slow, ok_mem.clone()]).with_max_in_flight(1);
        let spawned_first = sat_dispatcher.dispatch_background(msg.clone());
        assert_eq!(spawned_first, 1);
        tokio::task::yield_now().await;
        gate.notify_waiters();
        slow_done.notified().await;

        // Background success + failure logging branches
        let bg_ok_mem = Arc::new(InMemoryNotifier::new(
            ChannelName::try_new("bg-ok").unwrap(),
        ));
        let bg_ok_done = Arc::new(tokio::sync::Notify::new());
        let bg_ok = FanoutDispatcher::new(vec![Arc::new(SignalingNotifier {
            inner: bg_ok_mem.clone(),
            done: bg_ok_done.clone(),
        })]);
        assert_eq!(bg_ok.dispatch_background(msg.clone()), 1);

        let bg_fail_done = Arc::new(tokio::sync::Notify::new());
        let bg_fail = FanoutDispatcher::new(vec![Arc::new(SignalingNotifier {
            inner: Arc::new(InMemoryNotifier::fail_first_n(
                ChannelName::try_new("bg-err").unwrap(),
                1,
                500,
            )),
            done: bg_fail_done.clone(),
        })]);
        assert_eq!(bg_fail.dispatch_background(msg.clone()), 1);
        bg_ok_done.notified().await;
        bg_fail_done.notified().await;
        assert_eq!(bg_ok_mem.recorded().len(), 1);
        if !use_tracing {
            tracing::log::set_max_level(tracing::log::LevelFilter::Off);
        }
    }
}
