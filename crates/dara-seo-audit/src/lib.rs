#![forbid(unsafe_code)]
//! Deterministic technical SEO and GEO parsers/auditors for `robots.txt` (including AI crawlers),
//! `sitemap.xml`, `llms.txt`, and on-page HTML metadata.

pub mod html;
pub mod llms;
pub mod robots;
pub mod sitemap;

pub use html::{extract_html_seo, HtmlSeoSummary};
pub use llms::{parse_llms_txt, LlmsDocument, LlmsLink, LlmsSection};
pub use robots::{
    audit_ai_crawlers, evaluate_robots_path, parse_robots_txt, robots_pattern_matches,
    AiCrawlerStatus, RobotsDirective, RobotsGroup, RobotsRule, RobotsRuleset, KNOWN_AI_CRAWLERS,
};
pub use sitemap::{parse_sitemap_xml, SitemapEntry, SitemapReport};
