#[cfg(test)]
mod tests {
    use super::*;

    // Ident → <m:r> с курсивным стилем sty="i".
    #[test]
    fn ident_is_italic_math_run() {
        let omml = MathNode::Ident("x".into()).to_omml_inline();
        assert!(
            omml.contains("<m:sty m:val=\"i\"/>"),
            "ident должен быть italic: {omml}"
        );
        assert!(omml.contains("<m:t xml:space=\"preserve\">x</m:t>"));
    }

    // Число — прямым шрифтом (без sty="i").
    #[test]
    fn number_is_upright_math_run() {
        let omml = MathNode::Number("42".into()).to_omml_inline();
        assert!(
            !omml.contains("<m:sty m:val=\"i\"/>"),
            "число не должно быть italic: {omml}"
        );
        assert!(omml.contains("<m:t xml:space=\"preserve\">42</m:t>"));
    }

    // Имя функции — прямым шрифтом (sty="p").
    #[test]
    fn func_is_upright_style_p() {
        let omml = MathNode::Func("sin".into()).to_omml_inline();
        assert!(omml.contains("<m:sty m:val=\"p\"/>"));
    }

    // Frac: структура <m:f><m:num>...</m:num><m:den>...</m:den></m:f>.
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
        // Порядок: num должен предшествовать den.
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

    // SubSup: один общий <m:sSubSup>, оба потомка.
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

    // Квадратный корень: degHide=1, <m:rad>.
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

    // Корень n-й степени: degHide отсутствует.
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

    // Разделители: <m:d><m:dPr><m:begChr/><m:endChr/></m:dPr><m:e/>.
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

    // XML-escape операторов < > & в текстах.
    #[test]
    fn escape_xml_special_chars() {
        let n = MathNode::Sym("<".into());
        let omml = n.to_omml_inline();
        assert!(omml.contains("&lt;"));
        assert!(!omml.contains("<m:t xml:space=\"preserve\"><</m:t>"));
    }

    // Display-обёртка оборачивает в oMathPara с центровкой.
    #[test]
    fn display_wraps_in_omathpara_centered() {
        let n = MathNode::Ident("x".into());
        let omml = n.to_omml_display();
        assert!(omml.starts_with("<m:oMathPara>"));
        assert!(omml.ends_with("</m:oMathPara>"));
        assert!(omml.contains("<m:jc m:val=\"center\"/>"));
        assert!(omml.contains("<m:oMath>"));
    }

    // Inline-обёртка — только <m:oMath>, без <m:oMathPara>.
    #[test]
    fn inline_wraps_in_omath_only() {
        let n = MathNode::Ident("x".into());
        let omml = n.to_omml_inline();
        assert!(omml.starts_with("<m:oMath>"));
        assert!(!omml.contains("<m:oMathPara>"));
    }

    // Row склеивает потомков в один <m:oMath>.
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
        // Порядок сохранён.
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

    // symbol_lookup: основные типовые случаи из ВКР.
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

    // Регрессия C13: произведение в ЗНАМЕНАТЕЛЕ берётся в скобки (иначе
    // «a / b × c» прочиталось бы как (a/b)×c), а в числителе — нет.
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

    // Регрессия R2: `ast` (∗) и `star` (⋆) — разные символы.
    #[test]
    fn ast_and_star_map_to_distinct_operators() {
        assert_eq!(symbol_lookup("ast"), Some("\u{2217}"));
        assert_eq!(symbol_lookup("star"), Some("\u{22C6}"));
    }

    // Регрессия R1: ST_Char — ровно один символ; многосимвольный разделитель
    // усекается до первого символа, а не даёт нон-конформный m:val.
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
}
