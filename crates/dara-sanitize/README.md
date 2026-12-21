# dara-sanitize

Security sanitization primitives for web applications: HTML escaping, script-safe JSON-LD serialization, strict HTTPS and `href` validation, SQL `LIKE` escaping, and raster image magic-byte sniffing.

## Example

```rust
use dara_sanitize::{escape_html, safe_json_ld, sniff_image_format, validate_safe_href, ImageFormat};
use serde_json::json;

assert_eq!(escape_html("<b>A & B</b>"), "&lt;b&gt;A &amp; B&lt;/b&gt;");
let ld = safe_json_ld(&json!({ "name": "</script>" })).unwrap();
assert!(!ld.contains("</script>"));
assert!(validate_safe_href("javascript:alert(1)").is_err());
assert_eq!(sniff_image_format(b"\x89PNG\r\n\x1a\nrest"), Some(ImageFormat::Png));
```
