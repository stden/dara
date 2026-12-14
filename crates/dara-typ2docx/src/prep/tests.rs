#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn citation_simple_one_key() {
        let s = "Текст #src(<src-acme-guide>) ещё текст.";
        let out = replace_citations(s);
        assert!(
            out.contains("zzCITEMARKzz src-acme-guide zzCITEENDzz"),
            "got: {out}"
        );
    }

    #[test]
    fn citation_strips_redundant_src_prefix() {
        // A reference may be written as `<src-x>` or (theoretically) `<x>` —
        // the prefix should normalize to `src-x`.
        let s = "#src(<x>)";
        let out = replace_citations(s);
        assert!(out.contains("src-x"), "got: {out}");
    }

    #[test]
    fn citation_multiple_keys_join_by_comma() {
        let s = "См. #src(<src-a>, <src-b>, <src-c>).";
        let out = replace_citations(s);
        assert!(out.contains("zzCITEMARKzz src-a,src-b,src-c zzCITEENDzz"));
    }

    #[test]
    fn citation_ignores_comments_and_strings() {
        let s = r##""#src(<src-string>)"
// #src(<src-comment>)
/* #src(<src-block>) */
Текст #src(<src-real>)."##;
        let out = replace_citations(s);
        assert!(out.contains("zzCITEMARKzz src-real zzCITEENDzz"));
        assert!(!out.contains("src-string zzCITEENDzz"));
        assert!(!out.contains("src-comment zzCITEENDzz"));
        assert!(!out.contains("src-block zzCITEENDzz"));
    }

    #[test]
    fn bibitem_extracted_and_removed_from_source() {
        let s = r#"
До.

#bibitem("acme-guide", [Acme User Guide, 2020.])

После.
"#;
        let (cleaned, items) = extract_bibitems(s);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].key, "acme-guide");
        assert!(items[0].body.contains("User Guide"));
        assert!(!cleaned.contains("#bibitem"));
        assert!(cleaned.contains("До."));
        assert!(cleaned.contains("После."));
    }

    #[test]
    fn bibitem_with_nested_brackets_in_body() {
        let s = r#"#bibitem("multi", [Том [1] из коллекции. М.: Изд., 2020.])"#;
        let (_, items) = extract_bibitems(s);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].key, "multi");
        assert!(items[0].body.contains("Том [1] из коллекции"));
    }

    #[test]
    fn bibitem_ignores_comments_and_strings() {
        let s = r##""#bibitem("string", [bad])"
// #bibitem("comment", [bad])
/* #bibitem("block", [bad]) */
#bibitem("real", [good])
"##;
        let (cleaned, items) = extract_bibitems(s);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].key, "real");
        assert!(items[0].body.contains("good"));
        assert!(cleaned.contains("#bibitem(\"comment\""));
        assert!(cleaned.contains("#bibitem(\"block\""));
        assert!(cleaned.contains("#bibitem(\"string\""));
    }

    #[test]
    fn preprocess_runs_both_passes() {
        let s = r#"Тест #src(<src-a>).
#bibitem("a", [A. M., 2020.])
"#;
        let out = preprocess(s);
        assert!(out.text.contains("zzCITEMARKzz src-a zzCITEENDzz"));
        assert_eq!(out.bibitems.len(), 1);
        assert_eq!(out.bibitems[0].key, "a");
    }

    #[test]
    fn bibitem_edge_cases_cover_malformed_escapes_and_unclosed() {
        let cases = [
            // unbalanced #bibitem(
            r#"#bibitem("unclosed", [x]"#,
            // empty args, unquoted key, unclosed key, escaped char in key, empty src
            r#"#bibitem()"#,
            r#"#bibitem(badkey, [b])"#,
            r#"#bibitem('unterminated)"#,
            r#"#bibitem("unterminated"#,
            r#"#bibitem("a\"b", [body with "escaped \" quote"])"#,
            // unclosed string literal, nested string with escaped quote, and citation _/:
            r#"#bibitem("q", ["unterminated"#,
            r#""escaped \" string" #src(<>) #src(no_angle) #src(<k"#,
            r#"Ref #src(<ref_1:2>)"#,
            "/* unclosed block comment",
            r#"#bibitem("no_body")"#,
            r#"#bibitem("unclosed_body", [missing close"#,
            r#"#bibitem("unclosed_body", [missing close)"#,
        ];
        for case in cases {
            let _ = preprocess(case);
        }
        let (_, items) = extract_bibitems(r#"#bibitem("esc\"k", [Body "str \"ok\""])"#);
        assert_eq!(items.len(), 1);
        assert!(items[0].key.contains("esc"));
        assert!(items[0].body.contains("Body"));
    }
}
