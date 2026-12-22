//! Registry of crawlers whose `robots.txt` user-agent tokens are publicly
//! documented by their operators.
//!
//! Tokens without first-party documentation are deliberately left out.

use crate::robots::product_token;
use BotCategory::{AiSearch, AiTraining, AiUserFetch, Search, Social};

/// What a crawler fetches pages for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum BotCategory {
    /// Classic search engine indexing.
    Search,
    /// Collecting content to train AI models.
    AiTraining,
    /// Indexing content for AI-powered search answers.
    AiSearch,
    /// Fetching a page on behalf of a user's request to an AI assistant.
    AiUserFetch,
    /// Building link previews for social networks and messengers.
    Social,
}

impl BotCategory {
    /// `true` for the AI categories.
    #[must_use]
    pub const fn is_ai(self) -> bool {
        matches!(self, Self::AiTraining | Self::AiSearch | Self::AiUserFetch)
    }
}

/// A crawler with a documented `robots.txt` product token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct KnownBot {
    /// Product token to use in `User-agent:` lines.
    pub token: &'static str,
    /// Company or project that operates the crawler.
    pub operator: &'static str,
    /// What the crawler fetches pages for.
    pub category: BotCategory,
}

/// Every known crawler, grouped by category.
#[rustfmt::skip]
pub const KNOWN_BOTS: &[KnownBot] = &[
    KnownBot { token: "Googlebot", operator: "Google", category: Search },
    KnownBot { token: "Bingbot", operator: "Microsoft", category: Search },
    KnownBot { token: "Applebot", operator: "Apple", category: Search },
    KnownBot { token: "DuckDuckBot", operator: "DuckDuckGo", category: Search },
    KnownBot { token: "YandexBot", operator: "Yandex", category: Search },
    KnownBot { token: "GPTBot", operator: "OpenAI", category: AiTraining },
    KnownBot { token: "ClaudeBot", operator: "Anthropic", category: AiTraining },
    KnownBot { token: "Google-Extended", operator: "Google", category: AiTraining },
    KnownBot { token: "Applebot-Extended", operator: "Apple", category: AiTraining },
    KnownBot { token: "CCBot", operator: "Common Crawl", category: AiTraining },
    KnownBot { token: "Meta-ExternalAgent", operator: "Meta", category: AiTraining },
    KnownBot { token: "OAI-SearchBot", operator: "OpenAI", category: AiSearch },
    KnownBot { token: "Claude-SearchBot", operator: "Anthropic", category: AiSearch },
    KnownBot { token: "PerplexityBot", operator: "Perplexity", category: AiSearch },
    KnownBot { token: "YandexAdditional", operator: "Yandex", category: AiSearch },
    KnownBot { token: "Claude-User", operator: "Anthropic", category: AiUserFetch },
    KnownBot { token: "Perplexity-User", operator: "Perplexity", category: AiUserFetch },
    KnownBot { token: "Meta-ExternalFetcher", operator: "Meta", category: AiUserFetch },
    KnownBot { token: "facebookexternalhit", operator: "Meta", category: Social },
    KnownBot { token: "Twitterbot", operator: "X", category: Social },
    KnownBot { token: "LinkedInBot", operator: "LinkedIn", category: Social },
];

/// Finds a crawler by product token, ignoring ASCII case and any `/version` suffix.
///
/// ```
/// use dara_seo::bots::{find_bot, BotCategory};
///
/// let gptbot = find_bot("GPTBot/1.2").map(|known| known.category);
/// assert_eq!(gptbot, Some(BotCategory::AiTraining));
/// ```
#[must_use]
pub fn find_bot(token: &str) -> Option<&'static KnownBot> {
    let token = product_token(token);
    KNOWN_BOTS
        .iter()
        .find(|known| known.token.eq_ignore_ascii_case(token))
}

/// Crawlers in `category`.
pub fn bots_in(category: BotCategory) -> impl Iterator<Item = &'static KnownBot> {
    KNOWN_BOTS
        .iter()
        .filter(move |known| known.category == category)
}
