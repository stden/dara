//! Math IR and Office Math Markup Language (OMML) serializer.
//!
//! Serializes [`MathNode`] directly to OMML XML instead of shelling out to `pandoc`,
//! keeping the crate zero-external-dependency and preserving strict OOXML element ordering.

use std::fmt::Write as _;

/// Math AST node.
#[derive(Debug, Clone)]
pub enum MathNode {
    Row(Vec<MathNode>),
    Number(String),
    Ident(String),
    Sym(String),
    Func(String),
    Text(String),
    Frac(Box<MathNode>, Box<MathNode>),
    Sub(Box<MathNode>, Box<MathNode>),
    Sup(Box<MathNode>, Box<MathNode>),
    SubSup(Box<MathNode>, Box<MathNode>, Box<MathNode>),
    Root {
        degree: Option<Box<MathNode>>,
        radicand: Box<MathNode>,
    },
    Delim {
        open: String,
        close: String,
        body: Box<MathNode>,
    },
    Space,
}

impl MathNode {
    /// Inline wrapper `<m:oMath>...</m:oMath>` embedded alongside `<w:r>` runs.
    pub fn to_omml_inline(&self) -> String {
        let mut out = String::new();
        out.push_str("<m:oMath>");
        self.write_element(&mut out);
        out.push_str("</m:oMath>");
        out
    }

    /// Display wrapper `<m:oMathPara><m:oMath>...</m:oMath></m:oMathPara>`.
    pub fn to_omml_display(&self) -> String {
        let mut out = String::new();
        out.push_str(
            "<m:oMathPara>\
             <m:oMathParaPr><m:jc m:val=\"center\"/></m:oMathParaPr>\
             <m:oMath>",
        );
        self.write_element(&mut out);
        out.push_str("</m:oMath></m:oMathPara>");
        out
    }

    /// Linear Unicode math fallback representation for readable text previews.
    pub fn to_linear_text(&self) -> String {
        let mut out = String::new();
        self.write_linear_text(&mut out);
        normalize_linear_text(&out)
    }

    /// Serialize child contents inside an open OMML container (`<m:e>`, `<m:num>`, etc.).
    pub fn write_children(&self, out: &mut String) {
        match self {
            MathNode::Row(items) => {
                for it in items {
                    it.write_element(out);
                }
            }
            _ => self.write_element(out),
        }
    }

    /// Serialize this node together with its OMML wrapper tag (`<m:r>`, `<m:f>`, ...).
    pub fn write_element(&self, out: &mut String) {
        match self {
            MathNode::Row(items) => {
                for it in items {
                    it.write_element(out);
                }
            }
            MathNode::Number(n) => write_run(out, n, None), // upright
            MathNode::Ident(id) => write_run(out, id, Some("i")), // italic
            MathNode::Func(f) => write_run(out, f, Some("p")),
            MathNode::Sym(s) => write_run(out, s, None),
            MathNode::Text(t) => write_run(out, t, Some("p")),

            MathNode::Frac(num, den) => {
                out.push_str("<m:f><m:fPr><m:type m:val=\"bar\"/></m:fPr>");
                out.push_str("<m:num>");
                num.write_children(out);
                out.push_str("</m:num><m:den>");
                den.write_children(out);
                out.push_str("</m:den></m:f>");
            }
            MathNode::Sub(base, sub) => {
                out.push_str("<m:sSub><m:e>");
                base.write_children(out);
                out.push_str("</m:e><m:sub>");
                sub.write_children(out);
                out.push_str("</m:sub></m:sSub>");
            }
            MathNode::Sup(base, sup) => {
                out.push_str("<m:sSup><m:e>");
                base.write_children(out);
                out.push_str("</m:e><m:sup>");
                sup.write_children(out);
                out.push_str("</m:sup></m:sSup>");
            }
            MathNode::SubSup(base, sub, sup) => {
                out.push_str("<m:sSubSup><m:e>");
                base.write_children(out);
                out.push_str("</m:e><m:sub>");
                sub.write_children(out);
                out.push_str("</m:sub><m:sup>");
                sup.write_children(out);
                out.push_str("</m:sup></m:sSubSup>");
            }
            MathNode::Root { degree, radicand } => {
                out.push_str("<m:rad>");
                if degree.is_none() {
                    out.push_str("<m:radPr><m:degHide m:val=\"1\"/></m:radPr>");
                }
                out.push_str("<m:deg>");
                if let Some(d) = degree {
                    d.write_children(out);
                }
                out.push_str("</m:deg><m:e>");
                radicand.write_children(out);
                out.push_str("</m:e></m:rad>");
            }
            MathNode::Delim { open, close, body } => {
                out.push_str("<m:d><m:dPr>");
                // OMML `ST_Char` allows at most one char per delimiter side (empty allowed).
                let _ = write!(
                    out,
                    "<m:begChr m:val=\"{}\"/><m:endChr m:val=\"{}\"/>",
                    escape_xml_attr(&first_char(open)),
                    escape_xml_attr(&first_char(close))
                );
                out.push_str("</m:dPr><m:e>");
                body.write_children(out);
                out.push_str("</m:e></m:d>");
            }
            MathNode::Space => {
                write_run(out, "\u{2009}", None);
            }
        }
    }

    fn write_linear_text(&self, out: &mut String) {
        match self {
            MathNode::Row(items) => {
                for it in items {
                    it.write_linear_text(out);
                }
            }
            MathNode::Number(n) | MathNode::Ident(n) | MathNode::Func(n) | MathNode::Text(n) => {
                out.push_str(n)
            }
            MathNode::Sym(s) => write_linear_symbol(out, s),
            MathNode::Frac(num, den) => {
                out.push_str(&linear_fraction_part(num, false));
                out.push_str(" / ");
                out.push_str(&linear_fraction_part(den, true));
            }
            MathNode::Sub(base, sub) => {
                write_linear_script_base(base, out);
                out.push('_');
                out.push_str(&linear_script_part(sub));
            }
            MathNode::Sup(base, sup) => {
                write_linear_script_base(base, out);
                out.push('^');
                out.push_str(&linear_script_part(sup));
            }
            MathNode::SubSup(base, sub, sup) => {
                write_linear_script_base(base, out);
                out.push('_');
                out.push_str(&linear_script_part(sub));
                out.push('^');
                out.push_str(&linear_script_part(sup));
            }
            MathNode::Root { degree, radicand } => {
                match degree {
                    Some(d) => {
                        out.push_str("root_");
                        d.write_linear_text(out);
                    }
                    None => out.push_str("sqrt"),
                }
                out.push('(');
                radicand.write_linear_text(out);
                out.push(')');
            }
            MathNode::Delim { open, close, body } => {
                out.push_str(open);
                body.write_linear_text(out);
                out.push_str(close);
            }
            MathNode::Space => out.push(' '),
        }
    }
}

fn write_linear_symbol(out: &mut String, s: &str) {
    if is_spaced_linear_symbol(s) {
        out.push(' ');
        out.push_str(s);
        out.push(' ');
        return;
    }
    out.push_str(s);
}

fn linear_fraction_part(node: &MathNode, is_denominator: bool) -> String {
    let mut out = String::new();
    node.write_linear_text(&mut out);
    let text = normalize_linear_text(&out);
    if needs_fraction_parentheses(node, is_denominator) {
        format!("({text})")
    } else {
        text
    }
}

fn linear_script_part(node: &MathNode) -> String {
    let target = match node {
        MathNode::Delim { open, close, body } if open == "(" && close == ")" => body.as_ref(),
        _ => node,
    };
    let mut out = String::new();
    target.write_linear_text(&mut out);
    normalize_linear_text(&out)
}

fn write_linear_script_base(node: &MathNode, out: &mut String) {
    match node {
        MathNode::Sub(base, sub) => {
            write_linear_script_base(base, out);
            out.push('_');
            out.push_str(&linear_script_part(sub));
        }
        MathNode::Sup(base, sup) => {
            write_linear_script_base(base, out);
            out.push('^');
            out.push_str(&linear_script_part(sup));
        }
        MathNode::SubSup(base, sub, sup) => {
            write_linear_script_base(base, out);
            out.push('_');
            out.push_str(&linear_script_part(sub));
            out.push('^');
            out.push_str(&linear_script_part(sup));
        }
        _ => node.write_linear_text(out),
    }
}

fn needs_fraction_parentheses(node: &MathNode, is_denominator: bool) -> bool {
    match node {
        MathNode::Row(items) => items.iter().any(|it| match it {
            // Additive operators and comparisons need parentheses in either position;
            // multiplicative/division ops alter grouping only in denominators:
            // `a / b*c` parses as `(a/b)*c` rather than `a/(b*c)`.
            MathNode::Sym(s) => {
                matches!(s.as_str(), "+" | "-" | "−" | "=" | "<" | ">" | "≤" | "≥")
                    || (is_denominator && matches!(s.as_str(), "×" | "⋅" | "/" | "÷"))
            }
            _ => false,
        }),
        _ => false,
    }
}

fn is_spaced_linear_symbol(s: &str) -> bool {
    matches!(
        s,
        "=" | "+" | "-" | "−" | "×" | "⋅" | "/" | "÷" | "<" | ">" | "≤" | "≥" | "≈" | "≠" | "∼"
    )
}

fn normalize_linear_text(s: &str) -> String {
    let mut out = s.split_whitespace().collect::<Vec<_>>().join(" ");
    out = strip_chained_simple_subscript_parentheses(&out);
    for needle in ["( ", "[ ", "{ "] {
        out = out.replace(needle, &needle[..1]);
    }
    for needle in [" )", " ]", " }", " ,", " ;", " :", " ."] {
        out = out.replace(needle, &needle[1..]);
    }
    out
}

fn strip_chained_simple_subscript_parentheses(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;

    while let Some(pos) = rest.find("_(") {
        out.push_str(&rest[..pos]);
        let after_open = &rest[pos + 2..];

        let Some(close_pos) = after_open.find(')') else {
            out.push_str(&rest[pos..]);
            return out;
        };

        let script = &after_open[..close_pos];
        let after_close = &after_open[close_pos + 1..];
        if is_simple_subscript_text(script) && after_close.starts_with('_') {
            out.push('_');
            out.push_str(script);
            rest = after_close;
        } else {
            out.push_str("_(");
            rest = after_open;
        }
    }

    out.push_str(rest);
    out
}

fn is_simple_subscript_text(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ',' | ' ' | '\u{00A0}' | '-' | '−'))
}

/// `<m:r><m:rPr><m:sty m:val="i"/></m:rPr><m:t>x</m:t></m:r>`.
fn write_run(out: &mut String, text: &str, style: Option<&str>) {
    out.push_str("<m:r>");
    if let Some(s) = style {
        let _ = write!(out, "<m:rPr><m:sty m:val=\"{}\"/></m:rPr>", s);
    }
    out.push_str("<m:t xml:space=\"preserve\">");
    out.push_str(&escape_xml_text(text));
    out.push_str("</m:t></m:r>");
}

/// Extract the first character of a string (`ST_Char` takes a single char; empty stays empty).
fn first_char(s: &str) -> String {
    s.chars().next().map(String::from).unwrap_or_default()
}

fn escape_xml_text(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn escape_xml_attr(s: &str) -> String {
    escape_xml_text(s).replace('"', "&quot;")
}

include!("math_handler/symbols.rs");
include!("math_handler/tests.rs");
