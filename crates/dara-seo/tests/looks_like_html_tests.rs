use dara_seo::looks_like_html;

#[test]
fn detects_html_shells() {
    assert!(looks_like_html("<!DOCTYPE html><html></html>"));
    assert!(looks_like_html("\u{feff}  \n<HTML lang=\"en\">"));
    assert!(looks_like_html("<head><title>Acme</title></head>"));
}

#[test]
fn ignores_text_files() {
    assert!(!looks_like_html("User-agent: *\nAllow: /\n"));
    assert!(!looks_like_html("# Acme\n> Widgets"));
    assert!(!looks_like_html(&"ż".repeat(100)));
}
