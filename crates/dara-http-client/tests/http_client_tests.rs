#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use dara_http_client::{
    inject_correlation_headers, parse_retry_after, read_bounded_bytes, send_with_retry,
    HttpClientConfig, HttpClientError, RetryPolicy, REQUEST_ID_HEADER, TRACEPARENT_HEADER,
};
use http::{
    header::{HeaderMap, HeaderValue, RETRY_AFTER},
    StatusCode,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use wiremock::{
    matchers::{header, method, path},
    Mock, MockServer, ResponseTemplate,
};

async fn send_get(
    client: &reqwest::Client,
    policy: &RetryPolicy,
    url: &str,
) -> Result<reqwest::Response, HttpClientError> {
    send_with_retry(policy, || client.get(url)).await
}

#[tokio::test]
async fn config_retry_after_and_correlation_headers_work() {
    let default_cfg = HttpClientConfig::default();
    assert_eq!(default_cfg.timeout, Duration::from_secs(30));

    let cfg = HttpClientConfig::new()
        .with_timeout(Duration::from_secs(5))
        .with_connect_timeout(Duration::from_secs(2))
        .with_max_response_bytes(1024)
        .with_user_agent("acme-agent/1.0")
        .with_default_header("x-acme-env", "staging")
        .unwrap();
    let client = cfg.build_client().unwrap();

    assert!(HttpClientConfig::new()
        .with_default_header("bad header", "v")
        .is_err());
    assert!(HttpClientConfig::new()
        .with_default_header("x-good", "bad\nval")
        .is_err());

    let no_retry = RetryPolicy::none();
    assert_eq!(no_retry.max_retries, 0);
    let policy = RetryPolicy::default()
        .with_max_retries(2)
        .with_base_delay(Duration::from_millis(5))
        .with_max_delay(Duration::from_millis(25));
    assert_eq!(policy.delay_for_attempt(0, None), Duration::from_millis(5));
    assert_eq!(
        policy.delay_for_attempt(0, Some(Duration::from_secs(10))),
        Duration::from_millis(25)
    );
    assert!(RetryPolicy::is_retryable_status(
        StatusCode::TOO_MANY_REQUESTS
    ));
    assert!(RetryPolicy::is_retryable_status(
        StatusCode::SERVICE_UNAVAILABLE
    ));
    assert!(!RetryPolicy::is_retryable_status(StatusCode::BAD_REQUEST));

    let mut hdrs = HeaderMap::new();
    assert_eq!(parse_retry_after(&hdrs), None);
    hdrs.insert(RETRY_AFTER, HeaderValue::from_static("3"));
    assert_eq!(parse_retry_after(&hdrs), Some(Duration::from_secs(3)));

    let mut out_hdrs = HeaderMap::new();
    inject_correlation_headers(
        &mut out_hdrs,
        Some("req-123"),
        Some("00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01"),
    )
    .unwrap();
    inject_correlation_headers(&mut out_hdrs, None, None).unwrap();
    assert_eq!(out_hdrs.get(REQUEST_ID_HEADER).unwrap(), "req-123");
    assert!(out_hdrs.get(TRACEPARENT_HEADER).is_some());

    assert!(matches!(
        inject_correlation_headers(&mut out_hdrs, Some("   "), None),
        Err(HttpClientError::InvalidHeader(_))
    ));
    assert!(matches!(
        inject_correlation_headers(&mut out_hdrs, None, Some("bad\nvalue")),
        Err(HttpClientError::InvalidHeader(_))
    ));

    let srv = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/default-header"))
        .and(header("x-acme-env", "staging"))
        .and(header("user-agent", "acme-agent/1.0"))
        .respond_with(ResponseTemplate::new(200).set_body_string("ok"))
        .mount(&srv)
        .await;

    let resp = client
        .get(format!("{}/default-header", srv.uri()))
        .send()
        .await
        .unwrap();
    let bytes = read_bounded_bytes(resp, 1024).await.unwrap();
    assert_eq!(&bytes[..], b"ok");
}

#[tokio::test]
async fn send_with_retry_and_bounded_reader_cover_exhaustion_streaming_and_errors() {
    let srv = MockServer::start().await;
    let client = HttpClientConfig::new()
        .with_timeout(Duration::from_secs(5))
        .build_client()
        .unwrap();

    // Retry succeeds after 1st 429 response
    Mock::given(method("GET"))
        .and(path("/retry-once"))
        .respond_with(
            ResponseTemplate::new(429)
                .insert_header("Retry-After", "0")
                .set_body_string("slow down"),
        )
        .up_to_n_times(1)
        .mount(&srv)
        .await;
    Mock::given(method("GET"))
        .and(path("/retry-once"))
        .respond_with(ResponseTemplate::new(200).set_body_string("recovered"))
        .mount(&srv)
        .await;

    let policy = RetryPolicy::default()
        .with_max_retries(1)
        .with_base_delay(Duration::from_millis(1))
        .with_max_delay(Duration::from_millis(10));
    let url = format!("{}/retry-once", srv.uri());
    let resp = send_get(&client, &policy, &url).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        &read_bounded_bytes(resp, 64).await.unwrap()[..],
        b"recovered"
    );

    // Retry exhausted still returns final 503 response
    Mock::given(method("GET"))
        .and(path("/always-503"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&srv)
        .await;
    let exhausted_url = format!("{}/always-503", srv.uri());
    let exhausted = send_get(&client, &policy, &exhausted_url).await.unwrap();
    assert_eq!(exhausted.status(), StatusCode::SERVICE_UNAVAILABLE);

    // Content-Length overflow rejected before buffering
    Mock::given(method("GET"))
        .and(path("/too-big"))
        .respond_with(ResponseTemplate::new(200).set_body_string("0123456789abcdef"))
        .mount(&srv)
        .await;
    let big_resp = client
        .get(format!("{}/too-big", srv.uri()))
        .send()
        .await
        .unwrap();
    assert!(matches!(
        read_bounded_bytes(big_resp, 4).await,
        Err(HttpClientError::ResponseTooLarge {
            limit_bytes: 4,
            actual_bytes: 16
        })
    ));

    // Chunked streaming overflow without Content-Length
    let chunk_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let chunk_addr = chunk_listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut sock, _) = chunk_listener.accept().await.unwrap();
        let mut req_buf = [0u8; 512];
        let _ = sock.read(&mut req_buf).await;
        let _ = sock
            .write_all(
                b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n8\r\n12345678\r\n0\r\n\r\n",
            )
            .await;
    });
    let chunk_resp = client
        .get(format!("http://{chunk_addr}/stream"))
        .send()
        .await
        .unwrap();
    assert!(matches!(
        read_bounded_bytes(chunk_resp, 4).await,
        Err(HttpClientError::ResponseTooLarge { limit_bytes: 4, .. })
    ));

    // Truncated body stream hits chunk().await? Transport error
    let trunc_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let trunc_addr = trunc_listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut sock, _) = trunc_listener.accept().await.unwrap();
        let mut req_buf = [0u8; 512];
        let _ = sock.read(&mut req_buf).await;
        let _ = sock
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\npartial")
            .await;
        let _ = sock.shutdown().await;
    });
    let trunc_resp = client
        .get(format!("http://{trunc_addr}/truncated"))
        .send()
        .await
        .unwrap();
    assert!(matches!(
        read_bounded_bytes(trunc_resp, 200).await,
        Err(HttpClientError::Transport(_))
    ));

    // Unreachable port covers transport error in send_with_retry
    let closed_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let closed_addr = closed_listener.local_addr().unwrap();
    drop(closed_listener);
    let down_url = format!("http://{closed_addr}/down");
    let err = send_get(&client, &RetryPolicy::none(), &down_url).await;
    assert!(matches!(err, Err(HttpClientError::Transport(_))));
}

#[tokio::test]
async fn retry_policy_http_config_reader_and_error_edge_cases() {
    // Cover every variant of RetryPolicy::is_retryable_status and delay_for_attempt bounds.
    assert!(RetryPolicy::is_retryable_status(StatusCode::BAD_GATEWAY));
    assert!(RetryPolicy::is_retryable_status(
        StatusCode::GATEWAY_TIMEOUT
    ));
    assert!(!RetryPolicy::is_retryable_status(StatusCode::OK));

    let policy = RetryPolicy::default()
        .with_max_retries(5)
        .with_base_delay(Duration::from_millis(10))
        .with_max_delay(Duration::from_secs(1000));
    assert_eq!(policy, policy.clone());
    assert!(format!("{policy:?}").contains("max_retries: 5"));
    assert_eq!(
        policy.delay_for_attempt(20, None),
        Duration::from_millis(10) * (1u32 << 16)
    );
    assert_eq!(
        policy.delay_for_attempt(0, Some(Duration::from_millis(42))),
        Duration::from_millis(42)
    );

    // parse_retry_after edge cases: whitespace, HTTP-date, invalid UTF-8 bytes.
    let mut hdrs = HeaderMap::new();
    hdrs.insert(RETRY_AFTER, HeaderValue::from_static("  5  "));
    assert_eq!(parse_retry_after(&hdrs), Some(Duration::from_secs(5)));
    hdrs.insert(
        RETRY_AFTER,
        HeaderValue::from_static("Wed, 21 Oct 2026 07:28:00 GMT"),
    );
    assert_eq!(parse_retry_after(&hdrs), None);
    hdrs.insert(RETRY_AFTER, HeaderValue::from_bytes(&[0xFF]).unwrap());
    assert_eq!(parse_retry_after(&hdrs), None);

    // HttpClientConfig clamps zero max_response_bytes to 1 and propagates invalid builder headers.
    let clamped = HttpClientConfig::new().with_max_response_bytes(0);
    assert_eq!(clamped.max_response_bytes, 1);
    let invalid_ua = HttpClientConfig::new()
        .with_user_agent("bad\nagent")
        .build_client();
    assert!(matches!(invalid_ua, Err(HttpClientError::Transport(_))));

    // Format every HttpClientError variant via Display.
    let err_large = HttpClientError::ResponseTooLarge {
        limit_bytes: 4,
        actual_bytes: 8,
    };
    assert!(err_large.to_string().contains("exceeds limit of 4 bytes"));
    let err_hdr = HttpClientError::InvalidHeader("bad".to_string());
    assert!(err_hdr.to_string().contains("invalid HTTP header: bad"));
    let err_transport = invalid_ua.unwrap_err();
    assert!(err_transport.to_string().contains("HTTP transport error:"));

    // read_bounded_bytes handles an empty body and a multi-chunk response within max_bytes.
    let srv = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/empty"))
        .respond_with(ResponseTemplate::new(200).set_body_string(""))
        .mount(&srv)
        .await;
    let client = HttpClientConfig::new().build_client().unwrap();
    let empty_resp = client
        .get(format!("{}/empty", srv.uri()))
        .send()
        .await
        .unwrap();
    assert!(read_bounded_bytes(empty_resp, 64).await.unwrap().is_empty());

    let multi_chunk_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let multi_addr = multi_chunk_listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut sock, _) = multi_chunk_listener.accept().await.unwrap();
        let mut req_buf = [0u8; 512];
        let _ = sock.read(&mut req_buf).await;
        let _ = sock
            .write_all(
                b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n3\r\ndef\r\n0\r\n\r\n",
            )
            .await;
    });
    let chunked_ok = client
        .get(format!("http://{multi_addr}/multi"))
        .send()
        .await
        .unwrap();
    assert_eq!(
        &read_bounded_bytes(chunked_ok, 16).await.unwrap()[..],
        b"abcdef"
    );

    // Exercise a single send_with_retry closure type through both success and transport error paths.
    let ok_url = format!("{}/empty", srv.uri());
    let down_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let down_addr = down_listener.local_addr().unwrap();
    drop(down_listener);
    let down_url = format!("http://{down_addr}/down");
    let retry_policy = RetryPolicy::default()
        .with_max_retries(1)
        .with_base_delay(Duration::from_millis(1));
    for target in [&ok_url, &down_url] {
        let res = send_get(&client, &retry_policy, target).await;
        if target == &ok_url {
            assert_eq!(res.unwrap().status(), StatusCode::OK);
        } else {
            assert!(matches!(res, Err(HttpClientError::Transport(_))));
        }
    }
}
