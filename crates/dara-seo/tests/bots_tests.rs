#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashSet;

use dara_seo::bots::{bots_in, find_bot, BotCategory, KNOWN_BOTS};
use dara_seo::robots::product_token;

const CATEGORIES: [BotCategory; 5] = [
    BotCategory::Search,
    BotCategory::AiTraining,
    BotCategory::AiSearch,
    BotCategory::AiUserFetch,
    BotCategory::Social,
];

#[test]
fn finds_bots_by_token_ignoring_case_and_version() {
    let gpt = find_bot("gptbot/1.2").unwrap();
    assert_eq!(gpt.token, "GPTBot");
    assert_eq!(gpt.operator, "OpenAI");
    assert_eq!(gpt.category, BotCategory::AiTraining);
    assert_eq!(
        find_bot("OAI-SearchBot").unwrap().category,
        BotCategory::AiSearch
    );
    assert_eq!(
        find_bot("Claude-User").unwrap().category,
        BotCategory::AiUserFetch
    );
    assert_eq!(find_bot("Googlebot").unwrap().category, BotCategory::Search);
    assert_eq!(
        find_bot("Twitterbot").unwrap().category,
        BotCategory::Social
    );
    assert_eq!(find_bot("AliceBot"), None);
    assert_eq!(find_bot(""), None);
}

#[test]
fn covers_the_tokens_sites_commonly_target() {
    for token in [
        "Googlebot",
        "Bingbot",
        "GPTBot",
        "OAI-SearchBot",
        "Claude-User",
        "ClaudeBot",
        "Claude-SearchBot",
        "PerplexityBot",
        "Google-Extended",
        "Applebot-Extended",
        "CCBot",
        "Meta-ExternalAgent",
    ] {
        assert!(find_bot(token).is_some(), "{token} missing");
    }
}

#[test]
fn tokens_are_unique_valid_product_tokens() {
    let mut seen = HashSet::new();
    for known in KNOWN_BOTS {
        assert_eq!(product_token(known.token), known.token);
        assert!(
            seen.insert(known.token.to_ascii_lowercase()),
            "{} duplicated",
            known.token
        );
        assert!(!known.operator.is_empty());
    }
}

#[test]
fn every_category_is_populated() {
    for category in CATEGORIES {
        assert!(bots_in(category).count() > 0, "{category:?} empty");
        assert!(bots_in(category).all(|known| known.category == category));
    }
}

#[test]
fn ai_categories_are_flagged() {
    let ai: Vec<BotCategory> = CATEGORIES.into_iter().filter(|c| c.is_ai()).collect();
    assert_eq!(
        ai,
        [
            BotCategory::AiTraining,
            BotCategory::AiSearch,
            BotCategory::AiUserFetch
        ]
    );
}
