#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use dara_seo::robots::{product_token, GroupSelection, RobotsTxt, RuleKind, MAX_ROBOTS_BYTES};

const ACME_ROBOTS: &str = "\u{feff}# Acme robots policy
User-agent: *
Disallow: /private/
Allow: /private/public-page
Crawl-delay: 2.5

User-agent: GPTBot
user-agent: CCBot
Disallow: /

User-agent: Googlebot/2.1
Allow: /
Disallow: /tmp/*.html$

Sitemap: https://example.com/sitemap.xml
Sitemap: https://example.com/sitemap.xml
sitemap: https://example.com/news.xml # trailing comment
Sitemap:
";

fn acme() -> RobotsTxt {
    RobotsTxt::parse(ACME_ROBOTS)
}

#[test]
fn parses_groups_and_sitemaps() {
    let robots = acme();
    assert_eq!(robots.groups.len(), 3);
    assert_eq!(robots.groups[1].user_agents, ["GPTBot", "CCBot"]);
    assert_eq!(
        robots.sitemaps,
        [
            "https://example.com/sitemap.xml",
            "https://example.com/news.xml"
        ]
    );
    assert!(!robots.truncated);
}

#[test]
fn selects_the_named_group_case_insensitively() {
    let robots = acme();
    assert!(!robots.is_allowed("GPTBot/1.1", "/"));
    assert!(!robots.is_allowed("ccbot", "/docs"));
    assert!(robots.is_allowed("googlebot", "/tmp/"));
    assert!(!robots.is_allowed("Googlebot", "/tmp/a.html"));
    assert!(robots.is_allowed("Googlebot", "/tmp/a.html?x=1"));
    let decision = robots.decide("Googlebot", "/tmp/a.html");
    assert_eq!(decision.selection, GroupSelection::Agent);
    assert_eq!(
        decision.rule.map(ToString::to_string).as_deref(),
        Some("Disallow: /tmp/*.html$")
    );
}

#[test]
fn falls_back_to_the_wildcard_group() {
    let robots = acme();
    let decision = robots.decide("AliceBot", "/private/report");
    assert!(!decision.allowed);
    assert_eq!(decision.selection, GroupSelection::Wildcard);
    assert_eq!(
        decision.rule.map(|rule| rule.kind),
        Some(RuleKind::Disallow)
    );
    assert!(robots.is_allowed("AliceBot", "/private/public-page"));
    assert!(robots.is_allowed("*", "/"));
    assert_eq!(robots.decide("AliceBot", "/").rule, None);
}

#[test]
fn robots_txt_and_empty_paths() {
    let robots = acme();
    assert!(robots.is_allowed("GPTBot", "/robots.txt"));
    assert!(!robots.is_allowed("GPTBot", ""));
}

#[test]
fn crawl_delay_follows_group_selection() {
    let robots = acme();
    assert_eq!(
        robots.crawl_delay("AliceBot"),
        Some(Duration::from_millis(2500))
    );
    assert_eq!(robots.crawl_delay("Googlebot"), None);
}

#[test]
fn equal_length_tie_prefers_allow() {
    let disallow_first = RobotsTxt::parse("User-agent: *\nDisallow: /page\nAllow: /page\n");
    assert!(disallow_first.is_allowed("AliceBot", "/page"));
    let allow_first = RobotsTxt::parse("User-agent: *\nAllow: /page\nDisallow: /page\n");
    assert!(allow_first.is_allowed("AliceBot", "/page"));
    let longer_wins = RobotsTxt::parse("User-agent: *\nAllow: /p\nDisallow: /page\n");
    assert!(!longer_wins.is_allowed("AliceBot", "/page"));
}

#[test]
fn no_matching_group_allows_everything() {
    let empty = RobotsTxt::parse("");
    assert_eq!(
        empty.decide("AliceBot", "/").selection,
        GroupSelection::NoGroup
    );
    let other_only = RobotsTxt::parse("User-agent: BobBot\nDisallow: /\n");
    let decision = other_only.decide("AliceBot", "/");
    assert!(decision.allowed);
    assert_eq!(decision.selection, GroupSelection::NoGroup);
    assert_eq!(other_only.crawl_delay("AliceBot"), None);
}

#[test]
fn merges_groups_naming_the_same_agent() {
    let robots = RobotsTxt::parse(
        "User-agent: AliceBot\nDisallow: /a\n\nUser-agent: BobBot\nDisallow: /\n\nUser-agent: alicebot\nDisallow: /b\n",
    );
    assert!(!robots.is_allowed("AliceBot", "/a"));
    assert!(!robots.is_allowed("AliceBot", "/b"));
    assert!(robots.is_allowed("AliceBot", "/c"));
}

#[test]
fn tolerates_malformed_lines() {
    let text = "Disallow: /orphan\rCrawl-delay: 9\rUser-agent:\rDisallow: /nobody\r\
                User-agent: AliceBot\r\rno colon here\rUnknown: value\rDisallow:\r\
                Crawl-delay: fast\rCrawl-delay: -1\rDisallow: /secret\r";
    let robots = RobotsTxt::parse(text);
    assert_eq!(robots.groups.len(), 1);
    assert_eq!(robots.groups[0].user_agents, ["AliceBot"]);
    assert_eq!(robots.groups[0].rules.len(), 1);
    assert_eq!(robots.groups[0].crawl_delay, None);
    assert!(!robots.is_allowed("AliceBot", "/secret"));
    assert!(robots.is_allowed("AliceBot", "/orphan"));
}

#[test]
fn user_agent_after_rules_starts_a_new_group() {
    let robots =
        RobotsTxt::parse("User-agent: AliceBot\nCrawl-delay: 1\nUser-agent: BobBot\nDisallow: /\n");
    assert_eq!(robots.groups.len(), 2);
    assert_eq!(robots.crawl_delay("AliceBot"), Some(Duration::from_secs(1)));
    assert!(robots.is_allowed("AliceBot", "/"));
    assert!(!robots.is_allowed("BobBot", "/"));
}

#[test]
fn wildcards_and_end_anchors() {
    let robots = RobotsTxt::parse(
        "User-agent: *\nDisallow: /*.pdf$\nDisallow: /a*b*c\nDisallow: /fish*\nDisallow: /$\nDisallow: /*.php$\n",
    );
    let blocked = |path: &str| !robots.is_allowed("AliceBot", path);
    assert!(blocked("/docs/a.pdf"));
    assert!(!blocked("/docs/a.pdf?dl=1"));
    assert!(blocked("/axxbyyc"));
    assert!(blocked("/axxbyycdd"));
    assert!(!blocked("/axxc"));
    assert!(blocked("/fish.html"));
    assert!(blocked("/"));
    assert!(!blocked("/x"));
    assert!(blocked("/index.php"));
    assert!(!blocked("/index.php5"));
}

#[test]
fn star_matches_everything() {
    let robots = RobotsTxt::parse("User-agent: *\nDisallow: /*\n");
    assert!(!robots.is_allowed("AliceBot", "/"));
    assert!(!robots.is_allowed("AliceBot", "/any/path"));
}

#[test]
fn normalises_percent_encoding() {
    let robots = RobotsTxt::parse(
        "User-agent: *\nDisallow: /café\nDisallow: /%7ealice\nDisallow: /a%2fb\nDisallow: /100%\nDisallow: /%zz\nDisallow: /%+f\nDisallow: /%é\nDisallow: /end%a\nDisallow: /%az\n",
    );
    let blocked = |path: &str| !robots.is_allowed("AliceBot", path);
    assert!(blocked("/caf%C3%A9"));
    assert!(blocked("/café"));
    assert!(blocked("/~alice"));
    assert!(blocked("/a%2Fb"));
    assert!(!blocked("/a/b"));
    assert!(blocked("/100%"));
    assert!(blocked("/%zz"));
    assert!(blocked("/%+f"));
    assert!(blocked("/%é"));
    assert!(blocked("/end%a"));
    assert!(blocked("/%az"));
}

#[test]
fn product_token_stops_at_the_first_invalid_character() {
    assert_eq!(product_token("Mozilla/5.0 (compatible)"), "Mozilla");
    assert_eq!(product_token("  OAI-SearchBot/1.0"), "OAI-SearchBot");
    assert_eq!(product_token("Acme_Bot"), "Acme_Bot");
    assert_eq!(product_token("*"), "");
}

#[test]
fn oversized_input_is_truncated() {
    let mut text = String::from("User-agent: *\nDisallow: /a\n");
    text.push_str(&"#".repeat(MAX_ROBOTS_BYTES));
    let robots = RobotsTxt::parse(&text);
    assert!(robots.truncated);
    assert!(!robots.is_allowed("AliceBot", "/a"));
}

#[test]
fn rules_display_as_directives() {
    let robots = RobotsTxt::parse("User-agent: *\nAllow: /x\n");
    assert_eq!(robots.groups[0].rules[0].to_string(), "Allow: /x");
}
