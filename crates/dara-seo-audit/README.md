# dara-seo-audit

Zero-network deterministic Rust parsers and auditors for technical SEO and GEO: `robots.txt` (RFC 9309 + AI crawler evaluation), `sitemap.xml`, `llms.txt`, and on-page HTML metadata.

## Example

```rust
use dara_seo_audit::{audit_ai_crawlers, evaluate_robots_path, parse_robots_txt};

let rules = parse_robots_txt("User-agent: *\nDisallow: /admin/\nUser-agent: GPTBot\nDisallow: /\n");
assert!(evaluate_robots_path(&rules, "Googlebot", "/docs"));
assert!(!evaluate_robots_path(&rules, "GPTBot", "/docs"));
let statuses = audit_ai_crawlers(&rules, "/docs");
assert!(statuses.iter().any(|s| s.user_agent == "GPTBot" && !s.allowed));
```
