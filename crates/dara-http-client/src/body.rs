//! Size-capped reading of untrusted response bodies.

use bytes::Bytes;

use crate::HttpClientError;

/// Stream an HTTP response body while enforcing an upper bound of `max_bytes`.
///
/// Fails with [`HttpClientError::ResponseTooLarge`] as soon as the declared
/// `Content-Length` or the bytes received exceed the limit.
pub async fn read_bounded_bytes(
    resp: reqwest::Response,
    max_bytes: usize,
) -> Result<Bytes, HttpClientError> {
    read_capped(resp, max_bytes, false)
        .await
        .map(|(body, _)| body)
}

/// Read at most `max_bytes` of `resp`.
///
/// With `truncate == false` an oversized body is an error; with `truncate == true`
/// the first `max_bytes` are kept and the returned flag reports the truncation.
pub(crate) async fn read_capped(
    mut resp: reqwest::Response,
    max_bytes: usize,
    truncate: bool,
) -> Result<(Bytes, bool), HttpClientError> {
    if let Some(content_len) = resp.content_length().filter(|_| !truncate) {
        let actual = usize::try_from(content_len).unwrap_or(usize::MAX);
        if actual > max_bytes {
            return Err(too_large(max_bytes, actual));
        }
    }
    let mut buf = Vec::new();
    while let Some(chunk) = resp.chunk().await? {
        let next_len = buf.len().saturating_add(chunk.len());
        if next_len > max_bytes {
            if !truncate {
                return Err(too_large(max_bytes, next_len));
            }
            let remaining = max_bytes.saturating_sub(buf.len());
            buf.extend_from_slice(chunk.get(..remaining).unwrap_or_default());
            return Ok((Bytes::from(buf), true));
        }
        buf.extend_from_slice(&chunk);
    }
    Ok((Bytes::from(buf), false))
}

fn too_large(limit_bytes: usize, actual_bytes: usize) -> HttpClientError {
    HttpClientError::ResponseTooLarge {
        limit_bytes,
        actual_bytes,
    }
}
