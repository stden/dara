//! XML sitemap (`urlset`) and sitemap index (`sitemapindex`) parsing.

use html5gum::{Token, Tokenizer};

use crate::text::prefix_within;

const DEFAULT_MAX_SITEMAP_BYTES: usize = 50 * 1024 * 1024;
const DEFAULT_MAX_SITEMAP_ENTRIES: usize = 50_000;

/// Bounds for [`parse_sitemap_with_limits`]. The defaults are the sitemap
/// protocol's maximums: 50 MiB and 50,000 entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SitemapLimits {
    /// XML bytes read; the rest is ignored.
    pub max_input_bytes: usize,
    /// Entries kept; parsing stops after this many.
    pub max_entries: usize,
}

impl Default for SitemapLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: DEFAULT_MAX_SITEMAP_BYTES,
            max_entries: DEFAULT_MAX_SITEMAP_ENTRIES,
        }
    }
}

/// The root element of a sitemap document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SitemapKind {
    /// `<urlset>`: page URLs.
    UrlSet,
    /// `<sitemapindex>`: child sitemap URLs.
    Index,
}

/// One `<url>` or `<sitemap>` entry.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SitemapEntry {
    /// Trimmed `<loc>` text; never empty.
    pub loc: String,
    /// Trimmed `<lastmod>` text, if present and non-empty.
    pub lastmod: Option<String>,
}

/// A parsed sitemap or sitemap index.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Sitemap {
    /// Root element kind.
    pub kind: SitemapKind,
    /// Entries in document order.
    pub entries: Vec<SitemapEntry>,
    /// `true` when a [`SitemapLimits`] bound discarded data.
    pub truncated: bool,
}

/// Why a document is not a sitemap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SitemapError {
    /// The first element is neither `<urlset>` nor `<sitemapindex>`, for
    /// example an HTML fallback page.
    #[error("document root is neither <urlset> nor <sitemapindex>")]
    NotASitemap,
}

/// Parses a sitemap with [`SitemapLimits::default`].
///
/// # Errors
///
/// Returns [`SitemapError::NotASitemap`] when the root element is not a sitemap root.
pub fn parse_sitemap(xml: &str) -> Result<Sitemap, SitemapError> {
    parse_sitemap_with_limits(xml, &SitemapLimits::default())
}

/// Parses a sitemap within `limits`.
///
/// Element names are matched without case and with the root element's
/// namespace prefix, so `<sm:url>` works under `<sm:urlset>` while extension
/// elements such as `<image:loc>` are ignored. Entities and `CDATA` sections
/// in `<loc>` and `<lastmod>` are decoded and surrounding whitespace is trimmed.
/// Entries without a `<loc>` are skipped.
///
/// # Errors
///
/// Returns [`SitemapError::NotASitemap`] when the root element is not a sitemap root.
///
/// ```
/// use dara_seo::sitemap::{parse_sitemap, SitemapKind};
///
/// let xml = "<urlset><url><loc> https://example.com/ </loc></url></urlset>";
/// let sitemap = parse_sitemap(xml)?;
/// assert_eq!(sitemap.kind, SitemapKind::UrlSet);
/// assert_eq!(sitemap.entries[0].loc, "https://example.com/");
/// # Ok::<(), dara_seo::sitemap::SitemapError>(())
/// ```
pub fn parse_sitemap_with_limits(
    xml: &str,
    limits: &SitemapLimits,
) -> Result<Sitemap, SitemapError> {
    let (xml, cut) = prefix_within(xml, limits.max_input_bytes);
    let mut tokens = Tokenizer::new(xml).flatten();
    let (kind, prefix) = read_root(&mut tokens)?;
    let mut reader = EntryReader::new(kind, prefix);
    let mut sitemap = Sitemap {
        kind,
        entries: Vec::new(),
        truncated: cut,
    };
    for token in tokens {
        let Some(entry) = reader.feed(token) else {
            continue;
        };
        if sitemap.entries.len() == limits.max_entries {
            sitemap.truncated = true;
            break;
        }
        sitemap.entries.push(entry);
    }
    Ok(sitemap)
}

/// Finds the root element and returns its kind and namespace prefix.
fn read_root(tokens: impl Iterator<Item = Token>) -> Result<(SitemapKind, Vec<u8>), SitemapError> {
    for token in tokens {
        if let Token::StartTag(tag) = token {
            let (prefix, local) = split_name(&tag.name);
            let kind = match local {
                b"urlset" => SitemapKind::UrlSet,
                b"sitemapindex" => SitemapKind::Index,
                _ => break,
            };
            return Ok((kind, prefix.to_vec()));
        }
    }
    Err(SitemapError::NotASitemap)
}

/// Splits `prefix:local` into its parts; the prefix is empty when absent.
fn split_name(name: &[u8]) -> (&[u8], &[u8]) {
    match name.iter().position(|&byte| byte == b':') {
        Some(colon) => (&name[..colon], &name[colon + 1..]),
        None => (&[], name),
    }
}

/// The entry child element whose text is being collected.
#[derive(Clone, Copy)]
enum Field {
    Loc,
    Lastmod,
}

/// Collects `<loc>` and `<lastmod>` of `<url>` or `<sitemap>` entries.
struct EntryReader {
    entry_name: &'static [u8],
    prefix: Vec<u8>,
    entry: Option<(String, Option<String>)>,
    field: Option<Field>,
    text: String,
}

impl EntryReader {
    fn new(kind: SitemapKind, prefix: Vec<u8>) -> Self {
        let entry_name: &'static [u8] = match kind {
            SitemapKind::UrlSet => b"url",
            SitemapKind::Index => b"sitemap",
        };
        Self {
            entry_name,
            prefix,
            entry: None,
            field: None,
            text: String::new(),
        }
    }

    /// Consumes one token and returns an entry when one is complete.
    fn feed(&mut self, token: Token) -> Option<SitemapEntry> {
        match token {
            Token::StartTag(tag) => {
                let local = self.local_name(&tag.name)?;
                self.open(local);
                None
            }
            Token::EndTag(tag) => {
                let local = self.local_name(&tag.name)?;
                self.close(local)
            }
            Token::String(text) => {
                self.push_text(&text);
                None
            }
            Token::Comment(comment) => {
                let cdata = comment
                    .strip_prefix(b"[CDATA[")
                    .and_then(|rest| rest.strip_suffix(b"]]"))?;
                self.push_text(cdata);
                None
            }
            _ => None,
        }
    }

    /// The local name of an element in the root's namespace.
    fn local_name<'n>(&self, name: &'n [u8]) -> Option<&'n [u8]> {
        let (prefix, local) = split_name(name);
        (prefix == self.prefix.as_slice()).then_some(local)
    }

    fn open(&mut self, local: &[u8]) {
        if local == self.entry_name {
            self.entry = Some((String::new(), None));
            self.field = None;
            return;
        }
        if self.entry.is_none() {
            return;
        }
        self.field = match local {
            b"loc" => Some(Field::Loc),
            b"lastmod" => Some(Field::Lastmod),
            _ => None,
        };
        self.text.clear();
    }

    fn close(&mut self, local: &[u8]) -> Option<SitemapEntry> {
        if local == self.entry_name {
            self.field = None;
            let (loc, lastmod) = self.entry.take()?;
            return (!loc.is_empty()).then_some(SitemapEntry { loc, lastmod });
        }
        let (Some(field), Some((loc, lastmod))) = (self.field.take(), self.entry.as_mut()) else {
            return None;
        };
        let value = self.text.trim().to_string();
        match field {
            Field::Loc => *loc = value,
            Field::Lastmod => *lastmod = Some(value).filter(|text| !text.is_empty()),
        }
        None
    }

    fn push_text(&mut self, bytes: &[u8]) {
        if self.field.is_some() {
            self.text.push_str(&String::from_utf8_lossy(bytes));
        }
    }
}
