//! `llms.txt` parsing (<https://llmstxt.org/>).

/// A parsed `llms.txt`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct LlmsTxt {
    /// Text of the leading `# H1`.
    pub title: Option<String>,
    /// First `>` blockquote before any section, lines joined by spaces.
    pub summary: Option<String>,
    /// `## H2` sections in file order.
    pub sections: Vec<LlmsSection>,
}

/// One `## H2` section and its link list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct LlmsSection {
    /// Section heading text.
    pub name: String,
    /// `- [title](url): notes` items.
    pub links: Vec<LlmsLink>,
}

/// One `- [title](url): notes` list item.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct LlmsLink {
    /// Link text.
    pub title: String,
    /// Link target as written.
    pub url: String,
    /// Text after the link, without a leading `:`.
    pub notes: Option<String>,
}

impl LlmsTxt {
    /// Parses `llms.txt` text.
    ///
    /// The title is the first `# H1` before any section and the summary is the
    /// first `>` blockquote before any section. List items before the first
    /// `## H2` belong to the free-form details and are not collected.
    ///
    /// ```
    /// use dara_seo::llms_txt::LlmsTxt;
    ///
    /// let llms = LlmsTxt::parse(
    ///     "# Acme\n> Widgets for everyone.\n\n## Docs\n- [Guide](https://example.com/guide.md): Start here\n",
    /// );
    /// assert_eq!(llms.title.as_deref(), Some("Acme"));
    /// assert_eq!(llms.links().count(), 1);
    /// ```
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut llms = Self::default();
        let mut summary: Vec<&str> = Vec::new();
        let mut summary_closed = false;
        for line in text.lines().map(str::trim) {
            if let Some(name) = line.strip_prefix("## ") {
                llms.sections.push(LlmsSection {
                    name: name.trim().to_string(),
                    links: Vec::new(),
                });
                continue;
            }
            if let Some(quote) = line.strip_prefix('>') {
                if !summary_closed && llms.sections.is_empty() {
                    summary.push(quote.trim());
                }
                continue;
            }
            summary_closed |= !summary.is_empty();
            if let Some(section) = llms.sections.last_mut() {
                section.links.extend(parse_link(line));
            } else if let Some(title) = line.strip_prefix("# ") {
                if llms.title.is_none() {
                    llms.title = Some(title.trim().to_string());
                }
            }
        }
        let summary = summary
            .into_iter()
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>();
        llms.summary = (!summary.is_empty()).then(|| summary.join(" "));
        llms
    }

    /// Links of every section in file order.
    pub fn links(&self) -> impl Iterator<Item = &LlmsLink> {
        self.sections.iter().flat_map(|section| &section.links)
    }
}

/// Parses a `- [title](url): notes` or `* [title](url)` list item.
fn parse_link(line: &str) -> Option<LlmsLink> {
    let item = line.strip_prefix(['-', '*'])?.trim_start();
    let (title, rest) = item.strip_prefix('[')?.split_once("](")?;
    let (url, notes) = rest.split_once(')')?;
    let notes = notes.trim();
    let notes = notes.strip_prefix(':').unwrap_or(notes).trim();
    Some(LlmsLink {
        title: title.trim().to_string(),
        url: url.trim().to_string(),
        notes: (!notes.is_empty()).then(|| notes.to_string()),
    })
}
