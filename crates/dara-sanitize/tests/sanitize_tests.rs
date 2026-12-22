#![allow(clippy::unwrap_used, clippy::expect_used)]

use dara_sanitize::{
    escape_html, escape_like_pattern, safe_json_ld, sniff_image_format, substring_like_pattern,
    validate_https_url, validate_safe_href, ImageFormat, SanitizeError,
};
use serde::Serialize;
use serde_json::json;

struct JsonLdFixture(Option<serde_json::Value>);

impl Serialize for JsonLdFixture {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match &self.0 {
            Some(value) => value.serialize(serializer),
            None => Err(serde::ser::Error::custom("cannot serialize")),
        }
    }
}

#[test]
fn html_and_json_ld_escaping_prevent_script_breakout() {
    assert_eq!(
        escape_html(r#"<a href="x" title='y'>A & B</a>"#),
        "&lt;a href=&quot;x&quot; title=&#39;y&#39;&gt;A &amp; B&lt;/a&gt;"
    );

    let payload = json!({
        "name": "A & B </script><script>\u{2028}\u{2029}"
    });
    let encoded = safe_json_ld(&JsonLdFixture(Some(payload.clone()))).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&encoded).unwrap(),
        payload
    );
    assert!(!encoded.contains("</script>"));
    assert!(encoded.contains("\\u003c/script\\u003e"));
    assert!(encoded.contains("\\u0026"));
    assert!(encoded.contains("\\u2028\\u2029"));

    assert!(matches!(
        safe_json_ld(&JsonLdFixture(None)),
        Err(SanitizeError::Serialization(message)) if message == "cannot serialize"
    ));
}

#[test]
fn url_and_href_validators_reject_dangerous_inputs() {
    let ok = validate_https_url("https://example.test/docs?a=1").unwrap();
    assert_eq!(ok.as_str(), "https://example.test/docs?a=1");

    assert!(validate_https_url("   ").is_err());
    assert!(validate_https_url("https://example.test/a b").is_err());
    assert!(validate_https_url("https://example.test\\foo").is_err());
    assert!(validate_https_url("not a url").is_err());
    assert!(validate_https_url("http://example.test/").is_err());
    assert!(validate_https_url("https://user:pass@example.test/").is_err());

    assert_eq!(validate_safe_href("/pricing").unwrap(), "/pricing");
    assert_eq!(validate_safe_href("#faq").unwrap(), "#faq");
    assert_eq!(
        validate_safe_href("mailto:hi@example.test").unwrap(),
        "mailto:hi@example.test"
    );
    assert_eq!(
        validate_safe_href("tel:+12025550100").unwrap(),
        "tel:+12025550100"
    );
    assert_eq!(
        validate_safe_href("https://example.test/ok").unwrap(),
        "https://example.test/ok"
    );
    assert_eq!(
        validate_safe_href("http://example.test/ok").unwrap(),
        "http://example.test/ok"
    );

    assert!(validate_safe_href("").is_err());
    assert!(validate_safe_href("/bad\npath").is_err());
    assert!(validate_safe_href("//evil.example/path").is_err());
    assert!(validate_safe_href("not a url").is_err());
    assert!(validate_safe_href("javascript:alert(1)").is_err());
    assert!(validate_safe_href("data:text/html,<h1>x</h1>").is_err());
    assert!(validate_safe_href("http://[invalid").is_err());
    assert!(validate_https_url("not-a-url").is_err());
    assert!(validate_safe_href("https://user:pw@example.test/").is_err());
}

#[test]
fn sql_like_escaping_and_image_magic_byte_sniffing() {
    assert_eq!(escape_like_pattern(r"100%_a\b"), r"100\%\_a\\b");
    assert_eq!(substring_like_pattern("   "), None);
    assert_eq!(
        substring_like_pattern("  50%_off  "),
        Some(r"%50\%\_off%".to_string())
    );

    let cases = [
        (
            b"\x89PNG\r\n\x1a\n1234".as_slice(),
            ImageFormat::Png,
            "image/png",
            "png",
        ),
        (
            b"\xff\xd8\xff\xe01234".as_slice(),
            ImageFormat::Jpeg,
            "image/jpeg",
            "jpg",
        ),
        (
            b"RIFF\x00\x00\x00\x00WEBP".as_slice(),
            ImageFormat::Webp,
            "image/webp",
            "webp",
        ),
        (
            b"GIF89a1234".as_slice(),
            ImageFormat::Gif,
            "image/gif",
            "gif",
        ),
        (
            b"\x00\x00\x00\x1cftypavif".as_slice(),
            ImageFormat::Avif,
            "image/avif",
            "avif",
        ),
        (
            b"\x00\x00\x00\x1cftypavis".as_slice(),
            ImageFormat::Avif,
            "image/avif",
            "avif",
        ),
    ];
    for (bytes, fmt, mime, ext) in cases {
        assert_eq!(sniff_image_format(bytes), Some(fmt));
        assert_eq!(fmt.mime_type(), mime);
        assert_eq!(fmt.extension(), ext);
    }
    assert_eq!(
        sniff_image_format(b"<svg><script>alert(1)</script></svg>"),
        None
    );
    assert_eq!(sniff_image_format(b"hi"), None);
}

#[test]
fn adversarial_xss_and_scheme_smuggling_inputs_are_neutralized() {
    let polyglot = r#"jaVasCript:/*-/*`/*\`/*'/*"/**/(/* */oNcliCk=alert() )//</stYle/</titLe/</teXtarEa/</scRipt/--!>\x3csVg/<sVg/oNloAd=alert()//>\x3e"#;
    let escaped = escape_html(polyglot);
    assert!(!escaped.contains('<'));
    assert!(!escaped.contains('>'));
    assert!(!escaped.contains('"'));
    assert!(!escaped.contains('\''));

    let ld = safe_json_ld(&json!({ "bio": polyglot })).unwrap();
    assert!(!ld.contains('<'));
    assert!(!ld.contains('>'));
    assert!(!ld.contains('&'));

    for bad_href in [
        "JaVaScRiPt:alert(1)",
        "vbscript:msgbox(1)",
        "file:///etc/passwd",
        "https://example.test/a\r\nb",
        "https://example.test/a\0b",
        "///evil.example/path",
    ] {
        assert!(
            validate_safe_href(bad_href).is_err(),
            "expected {bad_href:?} to be rejected"
        );
    }

    for short in [&b""[..], &b"\x89PN"[..], &b"RIFF1234WEB"[..], &b"GIF87"[..]] {
        assert_eq!(sniff_image_format(short), None);
    }
}
