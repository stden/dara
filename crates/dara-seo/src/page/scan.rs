//! Tokenizer-driven extraction of page facts.

use html5gum::{DefaultEmitter, StartTag, Token, Tokenizer};
use url::Url;

use super::{Heading, Hreflang, Image, Link, LinkScope, PageFacts, PageLimits};
use crate::json_ld;
use crate::text::{collapse_whitespace, count_words, prefix_within, truncate_chars};

type Tag = StartTag<()>;

pub(super) fn scan(html: &str, page_url: &Url, limits: &PageLimits) -> PageFacts {
    let (html, cut) = prefix_within(html, limits.max_input_bytes);
    let mut scanner = Scanner::new(page_url, limits);
    scanner.facts.truncated = cut;
    let mut emitter = DefaultEmitter::default();
    emitter.naively_switch_states(true);
    for token in Tokenizer::new_with_emitter(html, emitter).flatten() {
        match token {
            Token::StartTag(tag) => scanner.start(&tag),
            Token::EndTag(tag) => scanner.end(&tag.name),
            Token::String(text) => scanner.text(&String::from_utf8_lossy(&text)),
            _ => {}
        }
    }
    scanner.finish()
}

/// Streaming state: facts so far plus the elements whose text is being collected.
struct Scanner<'a> {
    facts: PageFacts,
    limits: &'a PageLimits,
    page_url: &'a Url,
    base: Url,
    base_locked: bool,
    hidden_depth: usize,
    title: Option<String>,
    json_ld: Option<String>,
    heading: Option<Heading>,
    link: Option<Link>,
}

impl<'a> Scanner<'a> {
    fn new(page_url: &'a Url, limits: &'a PageLimits) -> Self {
        Self {
            facts: PageFacts::default(),
            limits,
            page_url,
            base: page_url.clone(),
            base_locked: false,
            hidden_depth: 0,
            title: None,
            json_ld: None,
            heading: None,
            link: None,
        }
    }

    fn start(&mut self, tag: &Tag) {
        let name: &[u8] = &tag.name;
        match name {
            b"html" => set_first(&mut self.facts.html_lang, attr(tag, "lang").map(trimmed)),
            b"base" => self.on_base(tag),
            b"meta" => self.on_meta(tag),
            b"link" => self.on_link(tag),
            b"a" => self.on_anchor(tag),
            b"img" => self.on_image(tag),
            b"script" => self.on_script(tag),
            b"title" => self.on_title(),
            _ => self.on_heading(name),
        }
        if opens_hidden(name, tag.self_closing) {
            self.hidden_depth += 1;
        }
    }

    fn end(&mut self, name: &[u8]) {
        match name {
            b"title" => self.finish_title(),
            b"script" => self.finish_json_ld(),
            b"a" => self.finish_link(),
            _ if heading_level(name).is_some() => self.finish_heading(),
            _ => {}
        }
        if opens_hidden(name, false) {
            self.hidden_depth = self.hidden_depth.saturating_sub(1);
        }
    }

    fn text(&mut self, text: &str) {
        if let Some(buffer) = self.json_ld.as_mut().or(self.title.as_mut()) {
            buffer.push_str(text);
            return;
        }
        if self.hidden_depth > 0 {
            return;
        }
        self.facts.word_count += count_words(text);
        if let Some(heading) = self.heading.as_mut() {
            heading.text.push_str(text);
        }
        if let Some(link) = self.link.as_mut() {
            link.text.push_str(text);
        }
    }

    fn finish(mut self) -> PageFacts {
        self.finish_title();
        self.finish_json_ld();
        self.finish_heading();
        self.finish_link();
        self.facts.json_ld.types = json_ld::json_ld_types(&self.facts.json_ld.blocks);
        self.facts
    }

    fn on_base(&mut self, tag: &Tag) {
        if self.base_locked {
            return;
        }
        if let Some(base) = attr(tag, "href").and_then(|href| self.page_url.join(href.trim()).ok())
        {
            self.base = base;
            self.base_locked = true;
        }
    }

    fn on_meta(&mut self, tag: &Tag) {
        let charset = attr(tag, "charset").map(|value| value.trim().to_ascii_lowercase());
        set_first(&mut self.facts.charset, charset);
        let Some(content) = attr(tag, "content") else {
            return;
        };
        let is_content_type = attr(tag, "http-equiv")
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("content-type"));
        if is_content_type {
            set_first(&mut self.facts.charset, charset_from_content_type(&content));
        }
        let Some(key) = attr(tag, "name").or_else(|| attr(tag, "property")) else {
            return;
        };
        let key = key.trim().to_ascii_lowercase();
        let max_chars = self.limits.max_text_chars;
        let facts = &mut self.facts;
        let slot = match key.as_str() {
            "description" => &mut facts.meta_description,
            "robots" => &mut facts.meta_robots,
            "viewport" => &mut facts.viewport,
            _ => return self.add_social(key, &content),
        };
        if slot.is_none() {
            let text = clean_text(&content, max_chars, &mut facts.truncated);
            set_first(slot, Some(text));
        }
    }

    /// Records the first value of an `og:*` or `twitter:*` meta key.
    fn add_social(&mut self, key: String, content: &str) {
        let facts = &mut self.facts;
        let map = if key.starts_with("og:") {
            &mut facts.open_graph
        } else if key.starts_with("twitter:") {
            &mut facts.twitter
        } else {
            return;
        };
        if content.trim().is_empty() || map.contains_key(&key) {
            return;
        }
        if map.len() >= self.limits.max_list_len {
            facts.truncated = true;
            return;
        }
        let text = clean_text(content, self.limits.max_text_chars, &mut facts.truncated);
        map.insert(key, text);
    }

    fn on_link(&mut self, tag: &Tag) {
        let rel = rel_tokens(tag);
        let Some(url) = attr(tag, "href").and_then(|href| self.resolve(&href)) else {
            return;
        };
        let has = |token: &str| rel.iter().any(|value| value == token);
        if has("icon") && self.facts.favicon.is_none() {
            self.facts.favicon = Some(url.clone());
        }
        if has("canonical") {
            self.push(|facts| &mut facts.canonicals, url.clone());
        }
        let lang = attr(tag, "hreflang")
            .map(trimmed)
            .filter(|lang| !lang.is_empty());
        if let (true, Some(lang)) = (has("alternate"), lang) {
            self.push(|facts| &mut facts.hreflangs, Hreflang { lang, url });
        }
    }

    fn on_anchor(&mut self, tag: &Tag) {
        self.finish_link();
        if self.hidden_depth > 0 {
            return;
        }
        let Some(href) = attr(tag, "href") else {
            return;
        };
        let url = self.resolve(&href);
        let scope = url
            .as_ref()
            .map_or(LinkScope::Other, |url| scope_of(url, self.page_url));
        self.link = Some(Link {
            href,
            url,
            rel: rel_tokens(tag),
            scope,
            text: String::new(),
        });
    }

    fn on_image(&mut self, tag: &Tag) {
        if self.hidden_depth > 0 {
            return;
        }
        let image = Image {
            src: attr(tag, "src").and_then(|src| self.resolve(&src)),
            alt: attr(tag, "alt").map(|alt| self.clean(&alt)),
        };
        self.push(|facts| &mut facts.images, image);
    }

    fn on_script(&mut self, tag: &Tag) {
        let is_json_ld = attr(tag, "type").is_some_and(|value| {
            let media_type = value.split(';').next().unwrap_or_default();
            media_type
                .trim()
                .eq_ignore_ascii_case("application/ld+json")
        });
        if is_json_ld {
            self.json_ld = Some(String::new());
        }
    }

    fn on_title(&mut self) {
        if self.hidden_depth == 0 && self.facts.title.is_none() {
            self.title = Some(String::new());
        }
    }

    fn on_heading(&mut self, name: &[u8]) {
        let Some(level) = heading_level(name) else {
            return;
        };
        self.finish_heading();
        if self.hidden_depth == 0 {
            self.heading = Some(Heading {
                level,
                text: String::new(),
            });
        }
    }

    fn finish_title(&mut self) {
        let Some(raw) = self.title.take() else {
            return;
        };
        let title = self.clean(&raw);
        set_first(&mut self.facts.title, Some(title));
    }

    fn finish_json_ld(&mut self) {
        let Some(raw) = self.json_ld.take() else {
            return;
        };
        match json_ld::parse_block(&raw) {
            Some(block) => self.push(|facts| &mut facts.json_ld.blocks, block),
            None => self.facts.json_ld.invalid_blocks += 1,
        }
    }

    fn finish_heading(&mut self) {
        let Some(mut heading) = self.heading.take() else {
            return;
        };
        heading.text = self.clean(&heading.text);
        self.push(|facts| &mut facts.headings, heading);
    }

    fn finish_link(&mut self) {
        let Some(mut link) = self.link.take() else {
            return;
        };
        link.text = self.clean(&link.text);
        self.push(|facts| &mut facts.links, link);
    }

    /// Appends to a list of `facts` unless it is full.
    fn push<T>(&mut self, list: impl FnOnce(&mut PageFacts) -> &mut Vec<T>, item: T) {
        let max = self.limits.max_list_len;
        let list = list(&mut self.facts);
        if list.len() < max {
            list.push(item);
        } else {
            self.facts.truncated = true;
        }
    }

    fn clean(&mut self, raw: &str) -> String {
        clean_text(raw, self.limits.max_text_chars, &mut self.facts.truncated)
    }

    fn resolve(&self, raw: &str) -> Option<Url> {
        self.base.join(raw.trim()).ok()
    }
}

/// Collapses whitespace and cuts the text to `max_chars`, flagging truncation.
fn clean_text(raw: &str, max_chars: usize, truncated: &mut bool) -> String {
    let mut text = collapse_whitespace(raw);
    if truncate_chars(&mut text, max_chars) {
        *truncated = true;
    }
    text
}

fn attr(tag: &Tag, name: &str) -> Option<String> {
    tag.attributes
        .get(name.as_bytes())
        .map(|value| String::from_utf8_lossy(value).into_owned())
}

fn rel_tokens(tag: &Tag) -> Vec<String> {
    attr(tag, "rel")
        .map(|rel| {
            rel.split_ascii_whitespace()
                .map(str::to_ascii_lowercase)
                .collect()
        })
        .unwrap_or_default()
}

fn trimmed(value: String) -> String {
    value.trim().to_string()
}

/// Stores `value` in an empty slot when it is non-empty.
fn set_first(slot: &mut Option<String>, value: Option<String>) {
    if slot.is_none() {
        *slot = value.filter(|text| !text.is_empty());
    }
}

/// Elements whose text is not visible page content.
fn opens_hidden(name: &[u8], self_closing: bool) -> bool {
    match name {
        b"svg" => !self_closing,
        b"script" | b"style" | b"noscript" | b"template" | b"title" => true,
        _ => false,
    }
}

fn heading_level(name: &[u8]) -> Option<u8> {
    match name {
        [b'h', level @ b'1'..=b'6'] => Some(level - b'0'),
        _ => None,
    }
}

fn charset_from_content_type(content: &str) -> Option<String> {
    let lower = content.to_ascii_lowercase();
    let (_, rest) = lower.split_once("charset=")?;
    let value = rest.split(';').next().unwrap_or_default();
    Some(value.trim().trim_matches(['"', '\'']).to_string())
}

fn scope_of(url: &Url, page_url: &Url) -> LinkScope {
    if !matches!(url.scheme(), "http" | "https") {
        return LinkScope::Other;
    }
    match (url.host_str(), page_url.host_str()) {
        (Some(host), Some(page_host)) if strip_www(host) == strip_www(page_host) => {
            LinkScope::Internal
        }
        _ => LinkScope::External,
    }
}

fn strip_www(host: &str) -> &str {
    host.strip_prefix("www.").unwrap_or(host)
}
