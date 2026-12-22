//! RFC 9309 `robots.txt` parsing and allow/disallow decisions.

use std::fmt;
use std::time::Duration;

mod pattern;

use crate::text::prefix_within;

/// Bytes of `robots.txt` parsed; RFC 9309 requires at least 500 KiB.
pub const MAX_ROBOTS_BYTES: usize = 512 * 1024;

/// Whether a rule allows or disallows matching paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RuleKind {
    /// `Allow:`
    Allow,
    /// `Disallow:`
    Disallow,
}

/// One `Allow` or `Disallow` line.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Rule {
    /// Allow or disallow.
    pub kind: RuleKind,
    /// Path pattern as written; never empty.
    pub pattern: String,
}

impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let directive = match self.kind {
            RuleKind::Allow => "Allow",
            RuleKind::Disallow => "Disallow",
        };
        write!(f, "{directive}: {}", self.pattern)
    }
}

/// A group: one or more `User-agent` lines followed by their rules.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Group {
    /// `User-agent` values as written, such as `*` or `GPTBot`.
    pub user_agents: Vec<String>,
    /// Rules in file order.
    pub rules: Vec<Rule>,
    /// Last valid `Crawl-delay` of the group (a common extension).
    pub crawl_delay: Option<Duration>,
}

/// Which groups a decision used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GroupSelection {
    /// Groups naming the crawler's product token.
    Agent,
    /// The `User-agent: *` groups.
    Wildcard,
    /// No group applies, so everything is allowed.
    NoGroup,
}

/// The outcome of [`RobotsTxt::decide`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Decision<'a> {
    /// Whether the crawler may fetch the path.
    pub allowed: bool,
    /// The most specific matching rule, if any.
    pub rule: Option<&'a Rule>,
    /// Which groups were consulted.
    pub selection: GroupSelection,
}

/// A parsed `robots.txt`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct RobotsTxt {
    /// Groups in file order.
    pub groups: Vec<Group>,
    /// Distinct `Sitemap` URLs in file order.
    pub sitemaps: Vec<String>,
    /// `true` when the input exceeded [`MAX_ROBOTS_BYTES`] and was cut.
    pub truncated: bool,
}

impl RobotsTxt {
    /// Parses `robots.txt` text, reading at most [`MAX_ROBOTS_BYTES`].
    ///
    /// Groups start at a `User-agent` line that follows a rule line; blank
    /// lines do not end a group. Lines before the first `User-agent`, unknown
    /// keys and lines without `:` are ignored.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let (text, truncated) =
            prefix_within(text.trim_start_matches('\u{feff}'), MAX_ROBOTS_BYTES);
        let mut robots = Self {
            truncated,
            ..Self::default()
        };
        let mut current: Option<Group> = None;
        let mut seen_rule = false;
        for line in text.split(['\r', '\n']) {
            let Some((key, value)) = split_line(line) else {
                continue;
            };
            match key.as_str() {
                "user-agent" => {
                    if seen_rule {
                        robots.close_group(current.take());
                        seen_rule = false;
                    }
                    let group = current.get_or_insert_with(Group::default);
                    if !value.is_empty() {
                        group.user_agents.push(value.to_string());
                    }
                }
                "allow" | "disallow" | "crawl-delay" => {
                    if let Some(group) = current.as_mut() {
                        seen_rule = true;
                        group.apply(&key, value);
                    }
                }
                "sitemap" => robots.add_sitemap(value),
                _ => {}
            }
        }
        robots.close_group(current);
        robots
    }

    fn close_group(&mut self, group: Option<Group>) {
        if let Some(group) = group {
            if !group.user_agents.is_empty() {
                self.groups.push(group);
            }
        }
    }

    fn add_sitemap(&mut self, value: &str) {
        if !value.is_empty() && !self.sitemaps.iter().any(|known| known == value) {
            self.sitemaps.push(value.to_string());
        }
    }

    /// Decides whether `user_agent` may fetch `path`.
    ///
    /// `user_agent` is a product token such as `GPTBot`; a trailing `/version`
    /// or comment is ignored, and `*` consults only the wildcard groups.
    /// `path` is the path plus optional query of the URL; empty means `/`.
    /// The longest matching pattern wins and `Allow` wins ties.
    #[must_use]
    pub fn decide(&self, user_agent: &str, path: &str) -> Decision<'_> {
        let (groups, selection) = self.select(user_agent);
        let path = pattern::normalize(if path.is_empty() { "/" } else { path });
        let mut best: Option<(usize, &Rule)> = None;
        if path != "/robots.txt" {
            for rule in groups.iter().flat_map(|group| &group.rules) {
                let rule_pattern = pattern::normalize(&rule.pattern);
                if pattern::matches(&rule_pattern, &path) && beats(best, rule_pattern.len(), rule) {
                    best = Some((rule_pattern.len(), rule));
                }
            }
        }
        Decision {
            allowed: best.is_none_or(|(_, rule)| rule.kind == RuleKind::Allow),
            rule: best.map(|(_, rule)| rule),
            selection,
        }
    }

    /// Shorthand for `decide(user_agent, path).allowed`.
    #[must_use]
    pub fn is_allowed(&self, user_agent: &str, path: &str) -> bool {
        self.decide(user_agent, path).allowed
    }

    /// The first `Crawl-delay` among the groups that apply to `user_agent`.
    #[must_use]
    pub fn crawl_delay(&self, user_agent: &str) -> Option<Duration> {
        let (groups, _) = self.select(user_agent);
        groups.iter().find_map(|group| group.crawl_delay)
    }

    /// Groups naming the product token, else the `*` groups (RFC 9309 section 2.2.1).
    fn select(&self, user_agent: &str) -> (Vec<&Group>, GroupSelection) {
        let token = product_token(user_agent);
        let named: Vec<&Group> = self
            .groups
            .iter()
            .filter(|group| group.user_agents.iter().any(|agent| names(agent, token)))
            .collect();
        if !named.is_empty() {
            return (named, GroupSelection::Agent);
        }
        let wildcard: Vec<&Group> = self
            .groups
            .iter()
            .filter(|group| group.user_agents.iter().any(|agent| agent == "*"))
            .collect();
        let selection = if wildcard.is_empty() {
            GroupSelection::NoGroup
        } else {
            GroupSelection::Wildcard
        };
        (wildcard, selection)
    }
}

impl Group {
    /// Applies an `allow`, `disallow` or `crawl-delay` line.
    fn apply(&mut self, key: &str, value: &str) {
        let kind = match key {
            "allow" => RuleKind::Allow,
            "disallow" => RuleKind::Disallow,
            _ => {
                if let Some(delay) = parse_delay(value) {
                    self.crawl_delay = Some(delay);
                }
                return;
            }
        };
        if !value.is_empty() {
            self.rules.push(Rule {
                kind,
                pattern: value.to_string(),
            });
        }
    }
}

/// Whether a rule matching with `length` octets replaces the current best.
fn beats(best: Option<(usize, &Rule)>, length: usize, rule: &Rule) -> bool {
    match best {
        None => true,
        Some((best_length, best_rule)) => {
            length > best_length
                || (length == best_length
                    && rule.kind == RuleKind::Allow
                    && best_rule.kind == RuleKind::Disallow)
        }
    }
}

/// Whether a `User-agent` value names `token` (case-insensitive product token).
fn names(agent: &str, token: &str) -> bool {
    let agent = product_token(agent);
    !agent.is_empty() && agent.eq_ignore_ascii_case(token)
}

/// Splits a line into a lower-cased key and a trimmed value, dropping comments.
fn split_line(line: &str) -> Option<(String, &str)> {
    let content = line.find('#').map_or(line, |hash| &line[..hash]);
    let (key, value) = content.split_once(':')?;
    Some((key.trim().to_ascii_lowercase(), value.trim()))
}

fn parse_delay(value: &str) -> Option<Duration> {
    let seconds = value.parse::<f64>().ok()?;
    Duration::try_from_secs_f64(seconds).ok()
}

/// Returns the product token at the start of a user-agent string: the leading
/// run of ASCII letters, `_` and `-` after any whitespace.
///
/// ```
/// assert_eq!(dara_seo::robots::product_token("GPTBot/1.2"), "GPTBot");
/// ```
#[must_use]
pub fn product_token(user_agent: &str) -> &str {
    let trimmed = user_agent.trim_start();
    let end = trimmed
        .find(|c: char| !(c.is_ascii_alphabetic() || c == '_' || c == '-'))
        .unwrap_or(trimmed.len());
    &trimmed[..end]
}
