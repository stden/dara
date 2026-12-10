#[cfg(test)]
mod tests {
    use super::*;

    // Ident -> <m:r> with italic style sty="i".
    #[test]
    fn ident_is_italic_math_run() {
        let omml = MathNode::Ident("x".into()).to_omml_inline();
        assert!(
            omml.contains("<m:sty m:val=\"i\"/>"),
            "ident должен быть italic: {omml}"
        );
        assert!(omml.contains("<m:t xml:space=\"preserve\">x</m:t>"));
    }

    // Numbers use upright style (without sty="i").
    #[test]
    fn number_is_upright_math_run() {
        let omml = MathNode::Number("42".into()).to_omml_inline();
        assert!(
            !omml.contains("<m:sty m:val=\"i\"/>"),
            "число не должно быть italic: {omml}"
        );
        assert!(omml.contains("<m:t xml:space=\"preserve\">42</m:t>"));
    }

    // Function names use upright style (sty="p").
    #[test]
    fn func_is_upright_style_p() {
        let omml = MathNode::Func("sin".into()).to_omml_inline();
        assert!(omml.contains("<m:sty m:val=\"p\"/>"));
    }

    // Frac: structure <m:f><m:num>...</m:num><m:den>...</m:den></m:f>.
    #[test]
    fn frac_emits_num_den_wrappers() {
        let n = MathNode::Frac(
            Box::new(MathNode::Ident("D".into())),
            Box::new(MathNode::Ident("N".into())),
        );
        let omml = n.to_omml_inline();
        assert!(omml.contains("<m:f>"));
        assert!(omml.contains("<m:num>"));
        assert!(omml.contains("</m:num>"));
        assert!(omml.contains("<m:den>"));
        assert!(omml.contains("</m:den>"));
        // Order: num must precede den.
        let num_pos = omml.find("<m:num>").unwrap();
        let den_pos = omml.find("<m:den>").unwrap();
        assert!(num_pos < den_pos);
    }

    // Sub: <m:sSub><m:e>base</m:e><m:sub>x</m:sub></m:sSub>.
    #[test]
    fn sub_emits_s_sub_wrapper() {
        let n = MathNode::Sub(
            Box::new(MathNode::Ident("R".into())),
            Box::new(MathNode::Ident("s".into())),
        );
        let omml = n.to_omml_inline();
        assert!(omml.contains("<m:sSub>"));
        assert!(omml.contains("<m:e>"));
        assert!(omml.contains("<m:sub>"));
    }

    // Sup: <m:sSup>.
    #[test]
    fn sup_emits_s_sup_wrapper() {
        let n = MathNode::Sup(
            Box::new(MathNode::Ident("x".into())),
            Box::new(MathNode::Number("2".into())),
        );
        let omml = n.to_omml_inline();
        assert!(omml.contains("<m:sSup>"));
        assert!(omml.contains("<m:sup>"));
        assert!(
            !omml.contains("<m:sSub>"),
            "sup не должен порождать sSub: {omml}"
        );
    }

    // SubSup: single shared <m:sSubSup> with both children.
    #[test]
    fn subsup_emits_s_sub_sup_with_both() {
        let n = MathNode::SubSup(
            Box::new(MathNode::Ident("x".into())),
            Box::new(MathNode::Ident("i".into())),
            Box::new(MathNode::Number("2".into())),
        );
        let omml = n.to_omml_inline();
        assert!(omml.contains("<m:sSubSup>"));
        assert!(omml.contains("<m:sub>"));
        assert!(omml.contains("<m:sup>"));
    }

    // Square root: degHide=1 inside <m:rad>.
    #[test]
    fn sqrt_hides_degree() {
        let n = MathNode::Root {
            degree: None,
            radicand: Box::new(MathNode::Ident("x".into())),
        };
        let omml = n.to_omml_inline();
        assert!(omml.contains("<m:rad>"));
        assert!(
            omml.contains("<m:degHide m:val=\"1\"/>"),
            "для sqrt ожидаем degHide=1: {omml}"
        );
    }

    // nth root: degHide is omitted.
    #[test]
    fn nth_root_shows_degree() {
        let n = MathNode::Root {
            degree: Some(Box::new(MathNode::Number("3".into()))),
            radicand: Box::new(MathNode::Ident("x".into())),
        };
        let omml = n.to_omml_inline();
        assert!(omml.contains("<m:rad>"));
        assert!(
            !omml.contains("<m:degHide"),
            "у корня n-й степени не должно быть degHide: {omml}"
        );
    }

    // Delimiters: <m:d><m:dPr><m:begChr/><m:endChr/></m:dPr><m:e/>.
    #[test]
    fn delim_emits_begchr_endchr() {
        let n = MathNode::Delim {
            open: "(".into(),
            close: ")".into(),
            body: Box::new(MathNode::Ident("x".into())),
        };
        let omml = n.to_omml_inline();
        assert!(omml.contains("<m:begChr m:val=\"(\"/>"));
        assert!(omml.contains("<m:endChr m:val=\")\"/>"));
    }

    // XML-escape `<`, `>`, `&` operators inside text.
    #[test]
    fn escape_xml_special_chars() {
        let n = MathNode::Sym("<".into());
        let omml = n.to_omml_inline();
        assert!(omml.contains("&lt;"));
        assert!(!omml.contains("<m:t xml:space=\"preserve\"><</m:t>"));
    }

    // Display wrapper wraps into centered oMathPara.
    #[test]
    fn display_wraps_in_omathpara_centered() {
        let n = MathNode::Ident("x".into());
        let omml = n.to_omml_display();
        assert!(omml.starts_with("<m:oMathPara>"));
        assert!(omml.ends_with("</m:oMathPara>"));
        assert!(omml.contains("<m:jc m:val=\"center\"/>"));
        assert!(omml.contains("<m:oMath>"));
    }

    // Inline wrapper uses only <m:oMath> without <m:oMathPara>.
    #[test]
    fn inline_wraps_in_omath_only() {
        let n = MathNode::Ident("x".into());
        let omml = n.to_omml_inline();
        assert!(omml.starts_with("<m:oMath>"));
        assert!(!omml.contains("<m:oMathPara>"));
    }

    // Row joins children into a single <m:oMath>.
    #[test]
    fn row_flattens_into_single_omath() {
        let n = MathNode::Row(vec![
            MathNode::Ident("a".into()),
            MathNode::Sym("+".into()),
            MathNode::Ident("b".into()),
        ]);
        let omml = n.to_omml_inline();
        let opens = omml.matches("<m:oMath>").count();
        let closes = omml.matches("</m:oMath>").count();
        assert_eq!(opens, 1);
        assert_eq!(closes, 1);
        // Order is preserved.
        let a = omml.find(">a<").unwrap();
        let plus = omml.find(">+<").unwrap();
        let b = omml.find(">b<").unwrap();
        assert!(a < plus && plus < b);
    }

    #[test]
    fn linear_text_keeps_formula_readable_without_omml_renderer() {
        let n = MathNode::Row(vec![
            MathNode::Sub(
                Box::new(MathNode::Ident("R".into())),
                Box::new(MathNode::Ident("s".into())),
            ),
            MathNode::Sym("=".into()),
            MathNode::Frac(
                Box::new(MathNode::Ident("D".into())),
                Box::new(MathNode::Ident("N".into())),
            ),
            MathNode::Sym("×".into()),
            MathNode::Number("100000".into()),
        ]);

        assert_eq!(n.to_linear_text(), "R_s = D / N × 100000");
    }

    #[test]
    fn linear_text_parenthesizes_fraction_denominator_with_sum() {
        let n = MathNode::Row(vec![
            MathNode::Ident("S".into()),
            MathNode::Sym("=".into()),
            MathNode::Frac(
                Box::new(MathNode::Ident("D".into())),
                Box::new(MathNode::Row(vec![
                    MathNode::Ident("D".into()),
                    MathNode::Sym("+".into()),
                    MathNode::Ident("I".into()),
                ])),
            ),
            MathNode::Sym("×".into()),
            MathNode::Number("100".into()),
            MathNode::Sym("%".into()),
        ]);

        assert_eq!(n.to_linear_text(), "S = D / (D + I) × 100%");
    }

    // symbol_lookup: common standard math symbols.
    #[test]
    fn symbol_lookup_covers_common_symbols() {
        assert_eq!(symbol_lookup("times"), Some("\u{00D7}"));
        assert_eq!(symbol_lookup("leq"), Some("\u{2264}"));
        assert_eq!(symbol_lookup("Delta"), Some("\u{0394}"));
        assert_eq!(symbol_lookup("alpha"), Some("\u{03B1}"));
        assert_eq!(symbol_lookup("sum"), Some("\u{2211}"));
        assert_eq!(symbol_lookup("определённо_нет_такого"), None);
    }

    #[test]
    fn is_known_function_recognises_trig_and_log() {
        assert!(is_known_function("sin"));
        assert!(is_known_function("log"));
        assert!(is_known_function("lim"));
        assert!(!is_known_function("foobar"));
    }

    // Regression C13: a product in the DENOMINATOR is parenthesized (otherwise
    // `a / b * c` would be read as `(a/b) * c`), whereas in the numerator it is not.
    #[test]
    fn linear_text_parenthesizes_denominator_product_but_not_numerator() {
        let denominator = MathNode::Frac(
            Box::new(MathNode::Ident("a".into())),
            Box::new(MathNode::Row(vec![
                MathNode::Ident("b".into()),
                MathNode::Sym("×".into()),
                MathNode::Ident("c".into()),
            ])),
        );
        assert_eq!(denominator.to_linear_text(), "a / (b × c)");

        let numerator = MathNode::Frac(
            Box::new(MathNode::Row(vec![
                MathNode::Ident("a".into()),
                MathNode::Sym("×".into()),
                MathNode::Ident("b".into()),
            ])),
            Box::new(MathNode::Ident("c".into())),
        );
        assert_eq!(numerator.to_linear_text(), "a × b / c");
    }

    // Regression R2: `ast` (*) and `star` (*) are distinct symbols.
    #[test]
    fn ast_and_star_map_to_distinct_operators() {
        assert_eq!(symbol_lookup("ast"), Some("\u{2217}"));
        assert_eq!(symbol_lookup("star"), Some("\u{22C6}"));
    }

    // Regression R1: ST_Char is strictly a single character; multi-char delimiters
    // are truncated to the first character instead of emitting an invalid m:val.
    #[test]
    fn delim_begchr_clamped_to_single_char() {
        let n = MathNode::Delim {
            open: "[[".into(),
            close: "]]".into(),
            body: Box::new(MathNode::Ident("x".into())),
        };
        let omml = n.to_omml_inline();
        assert!(omml.contains("<m:begChr m:val=\"[\"/>"), "{omml}");
        assert!(omml.contains("<m:endChr m:val=\"]\"/>"), "{omml}");
    }

    #[test]
    fn symbol_lookup_covers_entire_table() {
        let pairs = [
            ("times", "\u{00D7}"),
            ("cdot", "\u{22C5}"),
            ("div", "\u{00F7}"),
            ("pm", "\u{00B1}"),
            ("mp", "\u{2213}"),
            ("ast", "\u{2217}"),
            ("star", "\u{22C6}"),
            ("circ", "\u{2218}"),
            ("oplus", "\u{2295}"),
            ("otimes", "\u{2297}"),
            ("leq", "\u{2264}"),
            ("le", "\u{2264}"),
            ("geq", "\u{2265}"),
            ("ge", "\u{2265}"),
            ("neq", "\u{2260}"),
            ("ne", "\u{2260}"),
            ("approx", "\u{2248}"),
            ("equiv", "\u{2261}"),
            ("sim", "\u{223C}"),
            ("propto", "\u{221D}"),
            ("arrow", "\u{2192}"),
            ("arrow.r", "\u{2192}"),
            ("arrow.l", "\u{2190}"),
            ("arrow.l.r", "\u{2194}"),
            ("arrow.r.double", "\u{21D2}"),
            ("in", "\u{2208}"),
            ("notin", "\u{2209}"),
            ("subset", "\u{2282}"),
            ("subseteq", "\u{2286}"),
            ("cup", "\u{222A}"),
            ("cap", "\u{2229}"),
            ("emptyset", "\u{2205}"),
            ("forall", "\u{2200}"),
            ("exists", "\u{2203}"),
            ("infinity", "\u{221E}"),
            ("infty", "\u{221E}"),
            ("sum", "\u{2211}"),
            ("prod", "\u{220F}"),
            ("integral", "\u{222B}"),
            ("int", "\u{222B}"),
            ("alpha", "\u{03B1}"),
            ("beta", "\u{03B2}"),
            ("gamma", "\u{03B3}"),
            ("delta", "\u{03B4}"),
            ("epsilon", "\u{03B5}"),
            ("zeta", "\u{03B6}"),
            ("eta", "\u{03B7}"),
            ("theta", "\u{03B8}"),
            ("iota", "\u{03B9}"),
            ("kappa", "\u{03BA}"),
            ("lambda", "\u{03BB}"),
            ("mu", "\u{03BC}"),
            ("nu", "\u{03BD}"),
            ("xi", "\u{03BE}"),
            ("pi", "\u{03C0}"),
            ("rho", "\u{03C1}"),
            ("sigma", "\u{03C3}"),
            ("tau", "\u{03C4}"),
            ("phi", "\u{03C6}"),
            ("chi", "\u{03C7}"),
            ("psi", "\u{03C8}"),
            ("omega", "\u{03C9}"),
            ("Alpha", "\u{0391}"),
            ("Beta", "\u{0392}"),
            ("Gamma", "\u{0393}"),
            ("Delta", "\u{0394}"),
            ("Theta", "\u{0398}"),
            ("Lambda", "\u{039B}"),
            ("Xi", "\u{039E}"),
            ("Pi", "\u{03A0}"),
            ("Sigma", "\u{03A3}"),
            ("Phi", "\u{03A6}"),
            ("Psi", "\u{03A8}"),
            ("Omega", "\u{03A9}"),
            ("dif", "d"),
            ("partial", "\u{2202}"),
            ("nabla", "\u{2207}"),
        ];
        for (name, expected) in pairs {
            assert_eq!(symbol_lookup(name), Some(expected), "failed for {name}");
        }
        assert_eq!(symbol_lookup("nonexistent_sym"), None);
    }

    #[test]
    fn math_node_text_sup_roots_chained_scripts_and_linear_formatting() {
        let txt = MathNode::Text("note".into());
        assert!(txt.to_omml_inline().contains("note"));

        // Chained Sub, Sup, SubSup, Delim("("," )"), Root(Some/None), Space
        let chained = MathNode::Row(vec![
            MathNode::Sup(
                Box::new(MathNode::Sub(
                    Box::new(MathNode::Ident("x".into())),
                    Box::new(MathNode::Delim {
                        open: "(".into(),
                        close: ")".into(),
                        body: Box::new(MathNode::Ident("i".into())),
                    }),
                )),
                Box::new(MathNode::Number("2".into())),
            ),
            MathNode::Space,
            MathNode::Sub(
                Box::new(MathNode::SubSup(
                    Box::new(MathNode::Ident("y".into())),
                    Box::new(MathNode::Ident("a".into())),
                    Box::new(MathNode::Ident("b".into())),
                )),
                Box::new(MathNode::Ident("c".into())),
            ),
            MathNode::Space,
            MathNode::Sup(
                Box::new(MathNode::Sup(
                    Box::new(MathNode::Ident("z".into())),
                    Box::new(MathNode::Number("1".into())),
                )),
                Box::new(MathNode::Number("2".into())),
            ),
            MathNode::Space,
            MathNode::Root {
                degree: Some(Box::new(MathNode::Number("3".into()))),
                radicand: Box::new(MathNode::Ident("k".into())),
            },
            MathNode::Space,
            MathNode::Root {
                degree: None,
                radicand: Box::new(MathNode::Ident("m".into())),
            },
            MathNode::Space,
            MathNode::Delim {
                open: "[".into(),
                close: "]".into(),
                body: Box::new(MathNode::Ident("p".into())),
            },
        ]);
        let linear = chained.to_linear_text();
        assert!(linear.contains("x_i^2"), "{linear}");
        assert!(linear.contains("y_a^b_c"), "{linear}");
        assert!(linear.contains("z^1^2"), "{linear}");
        assert!(linear.contains("root_3(k)"), "{linear}");
        assert!(linear.contains("sqrt(m)"), "{linear}");
        assert!(linear.contains("[p]"), "{linear}");

        // Standalone SubSup linear text (lines 197-201)
        let standalone_ss = MathNode::SubSup(
            Box::new(MathNode::Ident("P".into())),
            Box::new(MathNode::Ident("i".into())),
            Box::new(MathNode::Number("2".into())),
        );
        assert_eq!(standalone_ss.to_linear_text(), "P_i^2");

        let mut children_buf = String::new();
        MathNode::Row(vec![MathNode::Ident("a".into()), MathNode::Space])
            .write_children(&mut children_buf);
        assert!(children_buf.contains(">a<"));

        // Exercise strip_chained_simple_subscript_parentheses branches directly:
        // 1) simple subscript followed by `_`
        assert_eq!(
            strip_chained_simple_subscript_parentheses("x_(a, b)_c"),
            "x_a, b_c"
        );
        // 2) non-simple subscript or not followed by `_` -> preserves `_(...)`
        assert_eq!(
            strip_chained_simple_subscript_parentheses("x_(a+b)_c"),
            "x_(a+b)_c"
        );
        // 3) unclosed `_(`
        assert_eq!(
            strip_chained_simple_subscript_parentheses("x_(unclosed"),
            "x_(unclosed"
        );
    }
}
