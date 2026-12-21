//! RFC 9309 `robots.txt` parser, longest-match path evaluator, and AI crawler auditor.

use serde::{Deserialize, Serialize};

/// Well-known AI search and training user-agent tokens.
pub const KNOWN_AI_CRAWLERS: [&str; 9] = [
    "GPTBot",
    "OAI-SearchBot",
    "Meta-ExternalAgent",
    "ClaudeBot",
    "PerplexityBot",
    "Google-Extended",
    "CCBot",
    "Applebot-Extended",
    "Bytespider",
];

/// Directive kind inside a `robots.txt` group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RobotsDirective {
    Allow,
    Disallow,
}

/// Single `Allow` or `Disallow` rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RobotsRule {
    pub directive: RobotsDirective,
    pub pattern: String,
}

/// Logical user-agent group parsed from `robots.txt`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RobotsGroup {
    pub user_agents: Vec<String>,
    pub rules: Vec<RobotsRule>,
}

/// Parsed `robots.txt` document.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RobotsRuleset {
    pub groups: Vec<RobotsGroup>,
    pub sitemaps: Vec<String>,
}

/// Access decision for a specific AI crawler against a path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiCrawlerStatus {
    pub user_agent: String,
    pub allowed: bool,
}

/// Parse a `robots.txt` document into user-agent groups and sitemap URLs.
#[must_use]
pub fn parse_robots_txt(raw: &str) -> RobotsRuleset {
    let mut ruleset = RobotsRuleset::default();
    let mut current: Option<RobotsGroup> = None;
    let mut saw_rule = false;

    for line in raw.lines() {
        let stripped = line.split('#').next().unwrap_or("").trim();
        if stripped.is_empty() {
            continue;
        }
        let Some((raw_key, raw_val)) = stripped.split_once(':') else {
            continue;
        };
        let key = raw_key.trim().to_ascii_lowercase();
        let value = raw_val.trim();
        match key.as_str() {
            "user-agent" if !value.is_empty() => {
                if saw_rule {
                    ruleset.groups.extend(current.take());
                    saw_rule = false;
                }
                let group = current.get_or_insert_with(|| RobotsGroup {
                    user_agents: Vec::new(),
                    rules: Vec::new(),
                });
                group.user_agents.push(value.to_string());
            }
            "allow" => {
                if let Some(group) = current.as_mut() {
                    saw_rule = true;
                    if !value.is_empty() {
                        group.rules.push(RobotsRule {
                            directive: RobotsDirective::Allow,
                            pattern: value.to_string(),
                        });
                    }
                }
            }
            "disallow" => {
                if let Some(group) = current.as_mut() {
                    saw_rule = true;
                    if !value.is_empty() {
                        group.rules.push(RobotsRule {
                            directive: RobotsDirective::Disallow,
                            pattern: value.to_string(),
                        });
                    }
                }
            }
            "sitemap" if !value.is_empty() => {
                ruleset.sitemaps.push(value.to_string());
            }
            _ => {}
        }
    }

    if let Some(group) = current {
        ruleset.groups.push(group);
    }
    ruleset
}

/// Match a `robots.txt` path pattern supporting `*` wildcards and trailing `$` anchor.
#[must_use]
pub fn robots_pattern_matches(pattern: &str, path: &str) -> bool {
    let (body, anchored_end) = match pattern.strip_suffix('$') {
        Some(prefix) => (prefix, true),
        None => (pattern, false),
    };
    let parts: Vec<&str> = body.split('*').collect();
    let mut cursor = 0usize;

    for (idx, part) in parts.iter().enumerate() {
        if part.is_empty() {
            continue;
        }
        if idx == 0 {
            if !path.starts_with(part) {
                return false;
            }
            cursor = part.len();
        } else if let Some(pos) = path[cursor..].find(part) {
            cursor += pos + part.len();
        } else {
            return false;
        }
    }

    if anchored_end {
        if body.ends_with('*') {
            return true;
        }
        return parts
            .last()
            .is_some_and(|last| path.ends_with(last) && cursor <= path.len());
    }
    true
}

/// Evaluate whether `user_agent` is allowed to crawl `path` under `ruleset` (RFC 9309 longest match;
/// ties favor `Allow`).
#[must_use]
pub fn evaluate_robots_path(ruleset: &RobotsRuleset, user_agent: &str, path: &str) -> bool {
    let needle = user_agent.trim().to_ascii_lowercase();
    let specific: Vec<&RobotsGroup> = ruleset
        .groups
        .iter()
        .filter(|g| {
            g.user_agents
                .iter()
                .any(|ua| ua != "*" && needle.contains(&ua.to_ascii_lowercase()))
        })
        .collect();
    let active: Vec<&RobotsGroup> = if specific.is_empty() {
        ruleset
            .groups
            .iter()
            .filter(|g| g.user_agents.iter().any(|ua| ua == "*"))
            .collect()
    } else {
        specific
    };

    let mut best: Option<(usize, RobotsDirective)> = None;
    for group in active {
        for rule in &group.rules {
            if robots_pattern_matches(&rule.pattern, path) {
                let len = rule.pattern.len();
                let replace = match best {
                    None => true,
                    Some((best_len, best_dir)) => {
                        len > best_len
                            || (len == best_len
                                && rule.directive == RobotsDirective::Allow
                                && best_dir == RobotsDirective::Disallow)
                    }
                };
                if replace {
                    best = Some((len, rule.directive));
                }
            }
        }
    }

    !matches!(best, Some((_, RobotsDirective::Disallow)))
}

/// Evaluate access for every crawler in [`KNOWN_AI_CRAWLERS`] against `path`.
#[must_use]
pub fn audit_ai_crawlers(ruleset: &RobotsRuleset, path: &str) -> Vec<AiCrawlerStatus> {
    KNOWN_AI_CRAWLERS
        .iter()
        .map(|ua| AiCrawlerStatus {
            user_agent: (*ua).to_string(),
            allowed: evaluate_robots_path(ruleset, ua, path),
        })
        .collect()
}
