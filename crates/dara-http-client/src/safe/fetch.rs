//! Redirect-following fetch with per-hop validation and pinned connections.

use std::{sync::Arc, time::Instant};

use http::{
    header::{AUTHORIZATION, COOKIE, LOCATION, PROXY_AUTHORIZATION},
    HeaderMap, StatusCode,
};
use reqwest::{redirect::Policy, Method};
use url::Url;

use super::{
    resolve::{resolve_public, PinnedResolver},
    target::validate_url,
    FetchMethod, FetchRequest, Fetched, Limits, Oversize, RedirectHop, SafeFetchError,
};
use crate::{body::read_capped, HttpClientError};

/// `GET url` under [`AddressPolicy::PublicOnly`](super::AddressPolicy::PublicOnly).
pub async fn fetch_public(url: &str, limits: &Limits) -> Result<Fetched, SafeFetchError> {
    fetch(&FetchRequest::get(url), limits).await
}

/// Perform `request`, following and re-validating redirects, within `limits`.
pub async fn fetch(request: &FetchRequest, limits: &Limits) -> Result<Fetched, SafeFetchError> {
    match tokio::time::timeout(limits.timeout, follow(request, limits)).await {
        Ok(result) => result,
        Err(_) => Err(SafeFetchError::Timeout(limits.timeout)),
    }
}

async fn follow(request: &FetchRequest, limits: &Limits) -> Result<Fetched, SafeFetchError> {
    let started = Instant::now();
    let mut url = validate_url(&request.url, request.policy)?;
    let mut headers = request.headers.clone();
    let mut redirect_chain = Vec::new();
    loop {
        let response = send_pinned(request, &url, &headers, limits).await?;
        let Some(next) = redirect_target(&url, &response)? else {
            let time_to_headers = started.elapsed();
            let status = response.status();
            let response_headers = response.headers().clone();
            let truncate = limits.oversize == Oversize::Truncate;
            let (body, truncated) = read_capped(response, limits.max_bytes, truncate).await?;
            return Ok(Fetched {
                status,
                headers: response_headers,
                body,
                truncated,
                final_url: url,
                redirect_chain,
                time_to_headers,
                elapsed: started.elapsed(),
            });
        };
        if redirect_chain.len() >= limits.max_redirects {
            return Err(SafeFetchError::TooManyRedirects(limits.max_redirects));
        }
        // `next` is validated and resolved by `send_pinned` on the next iteration.
        if next.origin() != url.origin() {
            drop_credentials(&mut headers);
        }
        redirect_chain.push(RedirectHop {
            from: url,
            status: response.status(),
            to: next.clone(),
        });
        url = next;
    }
}

/// Resolve and vet `url`, then send one request over a connection pinned to the
/// vetted addresses, with redirects and proxies disabled.
async fn send_pinned(
    request: &FetchRequest,
    url: &Url,
    headers: &HeaderMap,
    limits: &Limits,
) -> Result<reqwest::Response, SafeFetchError> {
    let addrs = resolve_public(url, request.policy).await?;
    let client = reqwest::Client::builder()
        .dns_resolver(Arc::new(PinnedResolver(addrs)))
        .no_proxy()
        .redirect(Policy::none())
        .connect_timeout(limits.connect_timeout)
        .user_agent(request.user_agent.as_str())
        .build()
        .map_err(HttpClientError::from)?;
    let response = client
        .request(method(request.method), url.clone())
        .headers(headers.clone())
        .send()
        .await
        .map_err(HttpClientError::from)?;
    Ok(response)
}

fn method(method: FetchMethod) -> Method {
    match method {
        FetchMethod::Get => Method::GET,
        FetchMethod::Head => Method::HEAD,
    }
}

/// `Location` target of a followable redirect, or `None` for a final response.
fn redirect_target(
    current: &Url,
    response: &reqwest::Response,
) -> Result<Option<Url>, SafeFetchError> {
    let is_redirect = matches!(
        response.status(),
        StatusCode::MOVED_PERMANENTLY
            | StatusCode::FOUND
            | StatusCode::SEE_OTHER
            | StatusCode::TEMPORARY_REDIRECT
            | StatusCode::PERMANENT_REDIRECT
    );
    let Some(location) = response.headers().get(LOCATION).filter(|_| is_redirect) else {
        return Ok(None);
    };
    location
        .to_str()
        .ok()
        .and_then(|raw| current.join(raw.trim()).ok())
        .map(Some)
        .ok_or(SafeFetchError::InvalidRedirect)
}

fn drop_credentials(headers: &mut HeaderMap) {
    for name in [AUTHORIZATION, COOKIE, PROXY_AUTHORIZATION] {
        headers.remove(name);
    }
}
