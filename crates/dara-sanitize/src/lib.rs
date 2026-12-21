#![forbid(unsafe_code)]
//! Web security sanitization primitives: HTML escaping, script-safe JSON-LD serialization,
//! strict URL/href validation, SQL `LIKE` escaping, and image magic-byte detection.

use serde::Serialize;
use thiserror::Error;
use url::Url;

/// Errors returned by sanitization and validation helpers.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SanitizeError {
    /// Input URL or link is empty, malformed, or uses a disallowed scheme/credentials.
    #[error("unsafe or invalid URL: {0}")]
    UnsafeUrl(String),
    /// JSON serialization failed.
    #[error("JSON serialization failed: {0}")]
    Serialization(String),
}

/// Escape `&`, `<`, `>`, `"`, and `'` for safe HTML text and attribute interpolation.
#[must_use]
pub fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

/// Serialize `value` as compact JSON safe to embed inside `<script type="application/ld+json">`.
///
/// Escapes `<`, `>`, `&`, U+2028, and U+2029 so untrusted strings cannot break out of a
/// `<script>` tag via `</script>` or `<!--`.
pub fn safe_json_ld<T: Serialize>(value: &T) -> Result<String, SanitizeError> {
    let raw =
        serde_json::to_string(value).map_err(|e| SanitizeError::Serialization(e.to_string()))?;
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            '&' => out.push_str("\\u0026"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            other => out.push(other),
        }
    }
    Ok(out)
}

/// Validate a strict `https://` URL without control characters, whitespace, or embedded credentials.
pub fn validate_https_url(raw: &str) -> Result<Url, SanitizeError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return Err(SanitizeError::UnsafeUrl(
            "URL contains forbidden whitespace or control characters".to_string(),
        ));
    }
    let parsed = Url::parse(trimmed).map_err(|e| SanitizeError::UnsafeUrl(e.to_string()))?;
    if parsed.scheme() != "https" {
        return Err(SanitizeError::UnsafeUrl(format!(
            "scheme '{}' is not https",
            parsed.scheme()
        )));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(SanitizeError::UnsafeUrl(
            "URL must not contain credentials".to_string(),
        ));
    }
    Ok(parsed)
}

/// Validate an HTML `href` attribute value.
///
/// Permits relative site paths (`/path`, `#anchor`), `mailto:`, `tel:`, and absolute `http:`/`https:`
/// URLs without credentials. Rejects `javascript:`, `data:`, `vbscript:`, protocol-relative `//`,
/// and control characters.
pub fn validate_safe_href(raw: &str) -> Result<String, SanitizeError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control() || c == '\\') {
        return Err(SanitizeError::UnsafeUrl(
            "href is empty or contains forbidden characters".to_string(),
        ));
    }
    if trimmed.starts_with("//") {
        return Err(SanitizeError::UnsafeUrl(
            "protocol-relative URLs are not allowed".to_string(),
        ));
    }
    if trimmed.starts_with('/') || trimmed.starts_with('#') {
        return Ok(trimmed.to_string());
    }
    let parsed = Url::parse(trimmed).map_err(|e| SanitizeError::UnsafeUrl(e.to_string()))?;
    match parsed.scheme() {
        "https" | "http" => {
            if !parsed.username().is_empty() || parsed.password().is_some() {
                return Err(SanitizeError::UnsafeUrl(
                    "URL must not contain credentials".to_string(),
                ));
            }
            Ok(parsed.to_string())
        }
        "mailto" | "tel" => Ok(parsed.to_string()),
        other => Err(SanitizeError::UnsafeUrl(format!(
            "disallowed href scheme '{other}'"
        ))),
    }
}

/// Escape `\`, `%`, and `_` for use in SQL `LIKE ... ESCAPE '\'` predicates.
#[must_use]
pub fn escape_like_pattern(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            other => out.push(other),
        }
    }
    out
}

/// Trim `raw` and wrap it as a safe `%...%` SQL `LIKE` substring pattern, returning `None` when blank.
#[must_use]
pub fn substring_like_pattern(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(format!("%{}%", escape_like_pattern(trimmed)))
}

/// Detected raster image format from file magic bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Webp,
    Gif,
    Avif,
}

impl ImageFormat {
    /// Canonical MIME type for this raster format.
    #[must_use]
    pub const fn mime_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Webp => "image/webp",
            Self::Gif => "image/gif",
            Self::Avif => "image/avif",
        }
    }

    /// Canonical lowercase file extension without leading dot.
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Webp => "webp",
            Self::Gif => "gif",
            Self::Avif => "avif",
        }
    }
}

/// Sniff a supported raster [`ImageFormat`] strictly from leading magic bytes.
///
/// Intentionally returns `None` for SVG/HTML/XML or unknown binary payloads.
#[must_use]
pub fn sniff_image_format(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.len() >= 8 && &bytes[..8] == b"\x89PNG\r\n\x1a\n" {
        return Some(ImageFormat::Png);
    }
    if bytes.len() >= 3 && &bytes[..3] == b"\xff\xd8\xff" {
        return Some(ImageFormat::Jpeg);
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(ImageFormat::Webp);
    }
    if bytes.len() >= 6 && (&bytes[..6] == b"GIF87a" || &bytes[..6] == b"GIF89a") {
        return Some(ImageFormat::Gif);
    }
    if bytes.len() >= 12
        && &bytes[4..8] == b"ftyp"
        && (&bytes[8..12] == b"avif" || &bytes[8..12] == b"avis")
    {
        return Some(ImageFormat::Avif);
    }
    None
}
