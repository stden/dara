//! `safe::fetch` against local `wiremock` servers (loopback is opted in per request).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use dara_http_client::{
    safe::{
        fetch, fetch_public, AddressPolicy, FetchMethod, FetchRequest, Limits, Oversize,
        SafeFetchError, UnsafeUrlError,
    },
    HttpClientError,
};
use http::{
    header::{AUTHORIZATION, COOKIE, LOCATION, USER_AGENT},
    HeaderValue, StatusCode,
};
use wiremock::{
    matchers::{header, method, path},
    Mock, MockServer, ResponseTemplate,
};

fn local(url: String) -> FetchRequest {
    FetchRequest::get(url).with_policy(AddressPolicy::AllowLoopback)
}

async fn mount(server: &MockServer, route: &str, response: ResponseTemplate) {
    Mock::given(path(route))
        .respond_with(response)
        .mount(server)
        .await;
}

fn redirect(status: u16, location: &str) -> ResponseTemplate {
    ResponseTemplate::new(status).insert_header(LOCATION.as_str(), location)
}

#[tokio::test]
async fn fetch_returns_status_headers_body_and_timings() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/page"))
        .and(header("accept", "text/html"))
        .and(header("user-agent", "acme-audit/1.0"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("x-robots-tag", "noindex")
                .set_body_string("<h1>Acme</h1>"),
        )
        .mount(&server)
        .await;

    let request = local(format!("{}/page", server.uri()))
        .with_header(http::header::ACCEPT, HeaderValue::from_static("text/html"))
        .with_user_agent("acme-audit/1.0");
    let fetched = fetch(&request, &Limits::default()).await.unwrap();

    assert_eq!(fetched.status, StatusCode::OK);
    assert_eq!(fetched.headers["x-robots-tag"], "noindex");
    assert_eq!(&fetched.body[..], b"<h1>Acme</h1>");
    assert!(!fetched.truncated);
    assert_eq!(fetched.final_url.as_str(), format!("{}/page", server.uri()));
    assert!(fetched.redirect_chain.is_empty());
    assert!(fetched.time_to_headers <= fetched.elapsed);
}

#[tokio::test]
async fn head_requests_use_the_head_method() {
    let server = MockServer::start().await;
    Mock::given(method("HEAD"))
        .and(path("/"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;

    let request = FetchRequest::head(server.uri()).with_policy(AddressPolicy::AllowLoopback);
    assert_eq!(request.method, FetchMethod::Head);
    let fetched = fetch(&request, &Limits::default()).await.unwrap();
    assert_eq!(fetched.status, StatusCode::NO_CONTENT);
    assert!(fetched.body.is_empty());
}

#[tokio::test]
async fn redirects_are_followed_and_recorded() {
    let server = MockServer::start().await;
    mount(&server, "/old", redirect(301, "/mid")).await;
    mount(&server, "/mid", redirect(308, "/new")).await;
    mount(
        &server,
        "/new",
        ResponseTemplate::new(200).set_body_string("ok"),
    )
    .await;

    let fetched = fetch(&local(format!("{}/old", server.uri())), &Limits::default())
        .await
        .unwrap();

    assert_eq!(fetched.final_url.path(), "/new");
    let hops: Vec<_> = fetched
        .redirect_chain
        .iter()
        .map(|hop| (hop.from.path(), hop.status.as_u16(), hop.to.path()))
        .collect();
    assert_eq!(hops, vec![("/old", 301, "/mid"), ("/mid", 308, "/new")]);
}

#[tokio::test]
async fn credentials_are_kept_on_same_origin_and_dropped_across_origins() {
    let server = MockServer::start().await;
    let port = server.address().port();
    mount(&server, "/start", redirect(302, "/same")).await;
    mount(
        &server,
        "/same",
        redirect(307, &format!("http://localhost:{port}/other")),
    )
    .await;
    mount(&server, "/other", ResponseTemplate::new(200)).await;

    let request = local(format!("{}/start", server.uri()))
        .with_header(AUTHORIZATION, HeaderValue::from_static("Bearer acme"))
        .with_header(COOKIE, HeaderValue::from_static("session=alice"));
    let fetched = fetch(&request, &Limits::default()).await.unwrap();
    assert_eq!(fetched.final_url.host_str(), Some("localhost"));

    let requests = server.received_requests().await.unwrap();
    let auth_by_path: Vec<_> = requests
        .iter()
        .map(|req| {
            (
                req.url.path(),
                req.headers.contains_key(AUTHORIZATION),
                req.headers.contains_key(COOKIE),
            )
        })
        .collect();
    assert_eq!(
        auth_by_path,
        vec![
            ("/start", true, true),
            ("/same", true, true),
            ("/other", false, false)
        ]
    );
}

#[tokio::test]
async fn redirect_limit_is_enforced() {
    let server = MockServer::start().await;
    mount(&server, "/a", redirect(302, "/b")).await;
    mount(&server, "/b", redirect(302, "/c")).await;
    let limits = Limits {
        max_redirects: 1,
        ..Limits::default()
    };

    let err = fetch(&local(format!("{}/a", server.uri())), &limits)
        .await
        .unwrap_err();
    assert!(matches!(err, SafeFetchError::TooManyRedirects(1)));
    assert_eq!(err.to_string(), "more than 1 redirects");
}

#[tokio::test]
async fn every_redirect_target_is_revalidated() {
    let server = MockServer::start().await;
    mount(&server, "/private", redirect(302, "http://10.0.0.1/")).await;
    mount(&server, "/scheme", redirect(302, "ftp://example.com/")).await;
    mount(
        &server,
        "/internal",
        redirect(302, "http://metadata.internal/"),
    )
    .await;

    let cases = [
        (
            "/private",
            UnsafeUrlError::NonPublicAddress("10.0.0.1".parse().unwrap()),
        ),
        ("/scheme", UnsafeUrlError::Scheme("ftp".to_string())),
        (
            "/internal",
            UnsafeUrlError::BlockedHost("metadata.internal".to_string()),
        ),
    ];
    for (route, expected) in cases {
        let err = fetch(
            &local(format!("{}{route}", server.uri())),
            &Limits::default(),
        )
        .await
        .unwrap_err();
        assert!(
            matches!(&err, SafeFetchError::Unsafe(actual) if *actual == expected),
            "{route}: {err}"
        );
    }
}

#[tokio::test]
async fn malformed_or_missing_locations_are_handled() {
    let server = MockServer::start().await;
    mount(&server, "/bad", redirect(301, "http://[::1")).await;
    mount(&server, "/none", ResponseTemplate::new(302)).await;
    mount(&server, "/cached", ResponseTemplate::new(304)).await;

    let err = fetch(&local(format!("{}/bad", server.uri())), &Limits::default())
        .await
        .unwrap_err();
    assert!(matches!(err, SafeFetchError::InvalidRedirect));

    for (route, status) in [("/none", 302), ("/cached", 304)] {
        let fetched = fetch(
            &local(format!("{}{route}", server.uri())),
            &Limits::default(),
        )
        .await
        .unwrap();
        assert_eq!(fetched.status.as_u16(), status);
        assert!(fetched.redirect_chain.is_empty());
    }
}

#[tokio::test]
async fn oversized_bodies_are_rejected_or_truncated() {
    let server = MockServer::start().await;
    mount(
        &server,
        "/big",
        ResponseTemplate::new(200).set_body_bytes(vec![b'a'; 64]),
    )
    .await;
    let url = format!("{}/big", server.uri());

    let reject = Limits {
        max_bytes: 16,
        ..Limits::default()
    };
    let err = fetch(&local(url.clone()), &reject).await.unwrap_err();
    assert!(matches!(
        err,
        SafeFetchError::Http(HttpClientError::ResponseTooLarge {
            limit_bytes: 16,
            ..
        })
    ));

    let truncate = Limits {
        oversize: Oversize::Truncate,
        ..reject
    };
    let fetched = fetch(&local(url), &truncate).await.unwrap();
    assert_eq!(fetched.body.len(), 16);
    assert!(fetched.truncated);
}

#[tokio::test]
async fn slow_servers_hit_the_overall_timeout() {
    let server = MockServer::start().await;
    mount(
        &server,
        "/slow",
        ResponseTemplate::new(200).set_delay(Duration::from_secs(5)),
    )
    .await;
    let limits = Limits {
        timeout: Duration::from_millis(100),
        ..Limits::default()
    };

    let err = fetch(&local(format!("{}/slow", server.uri())), &limits)
        .await
        .unwrap_err();
    assert!(matches!(err, SafeFetchError::Timeout(_)));
    assert!(err.to_string().contains("100ms"));
}

#[tokio::test]
async fn transport_and_client_build_failures_are_reported() {
    let closed_port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let err = fetch(
        &local(format!("http://127.0.0.1:{closed_port}/")),
        &Limits::default(),
    )
    .await
    .unwrap_err();
    assert!(matches!(
        err,
        SafeFetchError::Http(HttpClientError::Transport(_))
    ));

    let invalid_agent = local("http://127.0.0.1:9/".to_string()).with_user_agent("acme\nagent");
    let err = fetch(&invalid_agent, &Limits::default()).await.unwrap_err();
    assert!(matches!(
        err,
        SafeFetchError::Http(HttpClientError::Transport(_))
    ));
}

#[tokio::test]
async fn public_only_default_refuses_loopback_before_connecting() {
    let server = MockServer::start().await;
    mount(&server, "/", ResponseTemplate::new(200)).await;

    let err = fetch_public(&server.uri(), &Limits::default())
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        SafeFetchError::Unsafe(UnsafeUrlError::NonPublicAddress(_))
    ));
    let err = fetch_public("http://localhost/", &Limits::default())
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        SafeFetchError::Unsafe(UnsafeUrlError::BlockedHost(_))
    ));
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[test]
fn request_and_limit_defaults_are_strict() {
    let request = FetchRequest::get("https://example.com/");
    assert_eq!(request.method, FetchMethod::Get);
    assert_eq!(request.policy, AddressPolicy::PublicOnly);
    assert!(request.headers.get(USER_AGENT).is_none());
    assert_eq!(request.user_agent, "dara-http-client/0.1");

    let limits = Limits::default();
    assert_eq!(limits.max_bytes, 2 * 1024 * 1024);
    assert_eq!(limits.oversize, Oversize::Reject);
    assert_eq!(limits.max_redirects, 5);
    assert_eq!(limits.timeout, Duration::from_secs(15));
    assert_eq!(limits.connect_timeout, Duration::from_secs(5));
}
