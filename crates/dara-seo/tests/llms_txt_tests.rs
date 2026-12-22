#![allow(clippy::unwrap_used, clippy::expect_used)]

use dara_seo::llms_txt::LlmsTxt;

const ACME_LLMS: &str = "# Acme Docs

> Acme builds widgets.
> 
> Second summary line.

Details paragraph with [inline](https://example.com/inline).

- [Ignored before any section](https://example.com/ignored)

## Docs
- [Quick start](https://example.com/start.md): How to begin
* [API](https://example.com/api.md)
- not a link
- [broken title](no-close
- [no target] text
-  [Spaced](https://example.com/spaced.md)

## Optional
- [Changelog](https://example.com/changelog.md) extra notes

> Late quote ignored
# Late H1 ignored
";

#[test]
fn parses_title_summary_and_sections() {
    let llms = LlmsTxt::parse(ACME_LLMS);
    assert_eq!(llms.title.as_deref(), Some("Acme Docs"));
    assert_eq!(
        llms.summary.as_deref(),
        Some("Acme builds widgets. Second summary line.")
    );
    let names: Vec<&str> = llms.sections.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["Docs", "Optional"]);
    assert_eq!(llms.sections[0].links.len(), 3);
}

#[test]
fn parses_links_with_optional_notes() {
    let llms = LlmsTxt::parse(ACME_LLMS);
    let links: Vec<(&str, &str, Option<&str>)> = llms
        .links()
        .map(|link| {
            (
                link.title.as_str(),
                link.url.as_str(),
                link.notes.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        links,
        [
            (
                "Quick start",
                "https://example.com/start.md",
                Some("How to begin")
            ),
            ("API", "https://example.com/api.md", None),
            ("Spaced", "https://example.com/spaced.md", None),
            (
                "Changelog",
                "https://example.com/changelog.md",
                Some("extra notes")
            ),
        ]
    );
}

#[test]
fn empty_and_summary_free_documents() {
    assert_eq!(LlmsTxt::parse(""), LlmsTxt::default());
    let llms = LlmsTxt::parse("# Acme\n>\n\n## Docs\n");
    assert_eq!(llms.title.as_deref(), Some("Acme"));
    assert_eq!(llms.summary, None);
    assert!(llms.sections[0].links.is_empty());
    let llms = LlmsTxt::parse("# First\n# Second\n");
    assert_eq!(llms.title.as_deref(), Some("First"));
}
