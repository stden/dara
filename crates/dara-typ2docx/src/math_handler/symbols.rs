// ─── Typst -> Unicode symbol lookup table ────────────────────────────────

/// Typst symbol identifier -> Unicode glyph covering common operators, relations,
/// Greek letters, differentials, and arrows used in engineering documents.
pub fn symbol_lookup(name: &str) -> Option<&'static str> {
    Some(match name {
        // Binary operators
        "times" => "\u{00D7}",
        "cdot" => "\u{22C5}",
        "div" => "\u{00F7}",
        "pm" => "\u{00B1}",
        "mp" => "\u{2213}",
        "ast" => "\u{2217}",   // ∗ ASTERISK OPERATOR
        "star" => "\u{22C6}",  // ⋆ STAR OPERATOR
        "circ" => "\u{2218}",
        "oplus" => "\u{2295}",
        "otimes" => "\u{2297}",
        // Relations
        "leq" | "le" => "\u{2264}",
        "geq" | "ge" => "\u{2265}",
        "neq" | "ne" => "\u{2260}",
        "approx" => "\u{2248}",
        "equiv" => "\u{2261}",
        "sim" => "\u{223C}",
        "propto" => "\u{221D}",
        // Arrows
        "arrow" | "arrow.r" => "\u{2192}",
        "arrow.l" => "\u{2190}",
        "arrow.l.r" => "\u{2194}",
        "arrow.r.double" => "\u{21D2}",
        // Sets & logic
        "in" => "\u{2208}",
        "notin" => "\u{2209}",
        "subset" => "\u{2282}",
        "subseteq" => "\u{2286}",
        "cup" => "\u{222A}",
        "cap" => "\u{2229}",
        "emptyset" => "\u{2205}",
        "forall" => "\u{2200}",
        "exists" => "\u{2203}",
        "infinity" | "infty" => "\u{221E}",
        // Large operators
        "sum" => "\u{2211}",
        "prod" => "\u{220F}",
        "integral" | "int" => "\u{222B}",
        // Greek lowercase
        "alpha" => "\u{03B1}",
        "beta" => "\u{03B2}",
        "gamma" => "\u{03B3}",
        "delta" => "\u{03B4}",
        "epsilon" => "\u{03B5}",
        "zeta" => "\u{03B6}",
        "eta" => "\u{03B7}",
        "theta" => "\u{03B8}",
        "iota" => "\u{03B9}",
        "kappa" => "\u{03BA}",
        "lambda" => "\u{03BB}",
        "mu" => "\u{03BC}",
        "nu" => "\u{03BD}",
        "xi" => "\u{03BE}",
        "pi" => "\u{03C0}",
        "rho" => "\u{03C1}",
        "sigma" => "\u{03C3}",
        "tau" => "\u{03C4}",
        "phi" => "\u{03C6}",
        "chi" => "\u{03C7}",
        "psi" => "\u{03C8}",
        "omega" => "\u{03C9}",
        // Greek uppercase
        "Alpha" => "\u{0391}",
        "Beta" => "\u{0392}",
        "Gamma" => "\u{0393}",
        "Delta" => "\u{0394}",
        "Theta" => "\u{0398}",
        "Lambda" => "\u{039B}",
        "Xi" => "\u{039E}",
        "Pi" => "\u{03A0}",
        "Sigma" => "\u{03A3}",
        "Phi" => "\u{03A6}",
        "Psi" => "\u{03A8}",
        "Omega" => "\u{03A9}",
        // Differentials
        "dif" => "d",
        "partial" => "\u{2202}",
        "nabla" => "\u{2207}",
        _ => return None,
    })
}

pub fn is_known_function(name: &str) -> bool {
    matches!(
        name,
        "sin"
            | "cos"
            | "tan"
            | "cot"
            | "sec"
            | "csc"
            | "arcsin"
            | "arccos"
            | "arctan"
            | "sinh"
            | "cosh"
            | "tanh"
            | "log"
            | "ln"
            | "lg"
            | "exp"
            | "min"
            | "max"
            | "lim"
            | "sup"
            | "inf"
            | "det"
            | "dim"
            | "mod"
            | "arg"
    )
}

