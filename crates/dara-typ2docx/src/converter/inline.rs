fn runs_from_inline(content: &Content) -> Vec<Run> {
    let mut out = Vec::new();
    collect_inline(content, TextStyle::Normal, None, &mut out);
    merge_text(&mut out);
    out
}

/// Font size in half-points (`<w:sz>`) when explicitly set via `#text(size: ...)`.
///
/// 14 pt (28 half-points) is the canonical `Normal` body size, so 14 pt is treated
/// as inherited (`None`) to avoid emitting redundant inline `<w:sz>` on every run.
fn explicit_text_size(styles: &Styles) -> Option<u32> {
    let chain = StyleChain::new(styles);
    if !chain.has(TextElem::size) {
        return None;
    }
    let pt = chain.get_cloned(TextElem::size).0.abs.to_pt();
    if pt <= 0.0 {
        return None; // Em-relative sizes are skipped in inline run attributes.
    }
    let half_points = (pt * 2.0).round() as u32;
    (half_points != 28).then_some(half_points)
}

fn explicit_text_style(styles: &Styles, base: TextStyle) -> TextStyle {
    let chain = StyleChain::new(styles);
    let bold = if chain.has(TextElem::weight) {
        chain.get_cloned(TextElem::weight).to_number() >= 700
    } else {
        base.is_bold()
    };
    let italic = if chain.has(TextElem::style) {
        chain.get_cloned(TextElem::style) != FontStyle::Normal
    } else {
        base.is_italic()
    };
    TextStyle::from_flags(bold, italic)
}

fn collect_inline(
    content: &Content,
    style: TextStyle,
    size: Option<u32>,
    out: &mut Vec<Run>,
) {
    if let Some(seq) = content.to_packed::<SequenceElem>() {
        for child in &seq.children {
            collect_inline(child, style, size, out);
        }
        return;
    }

    if let Some(styled) = content.to_packed::<StyledElem>() {
        let style = explicit_text_style(&styled.styles, style);
        let size = explicit_text_size(&styled.styles).or(size);
        collect_inline(&styled.child, style, size, out);
        return;
    }

    if let Some(t) = content.to_packed::<TextElem>() {
        out.push(Run::Text {
            text: t.text.to_string(),
            style,
            size,
        });
        return;
    }

    if content.is::<SpaceElem>() {
        out.push(Run::Text {
            text: " ".into(),
            style,
            size,
        });
        return;
    }

    if content.is::<LinebreakElem>() {
        out.push(Run::LineBreak);
        return;
    }

    if let Some(q) = content.to_packed::<SmartQuoteElem>() {
        let double = q.double.get(StyleChain::default());
        let c = if double { '«' } else { '\'' };
        out.push(Run::Text {
            text: c.to_string(),
            style,
            size,
        });
        return;
    }

    if let Some(s) = content.to_packed::<StrongElem>() {
        collect_inline(&s.body, style.with_bold(), size, out);
        return;
    }

    if let Some(e) = content.to_packed::<EmphElem>() {
        collect_inline(&e.body, style.with_italic(), size, out);
        return;
    }

    if let Some(u) = content.to_packed::<TextUnderlineElem>() {
        collect_inline(&u.body, style.with_underline(), size, out);
        return;
    }

    if let Some(box_elem) = content.to_packed::<BoxElem>() {
        if let Some(body) = box_elem
            .body
            .as_option()
            .as_ref()
            .and_then(|opt| opt.as_ref())
        {
            collect_inline(body, style, size, out);
        }
        return;
    }

    if let Some(pad) = content.to_packed::<PadElem>() {
        collect_inline(&pad.body, style, size, out);
        return;
    }

    // Inline raw / code (`` `code` ``). Block raw is emitted as an inline run without breaks.
    if let Some(r) = content.to_packed::<RawElem>() {
        let text = match &r.text {
            RawContent::Text(s) => s.to_string(),
            RawContent::Lines(lines) => lines
                .iter()
                .map(|(s, _)| s.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        };
        out.push(Run::Code(text));
        return;
    }

    if let Some(l) = content.to_packed::<LinkElem>() {
        match &l.dest {
            LinkTarget::Dest(Destination::Url(url)) => {
                let mut body = Vec::new();
                collect_inline(&l.body, style, size, &mut body);
                merge_text(&mut body);
                out.push(Run::Hyperlink {
                    url: url.as_str().to_string(),
                    body,
                });
                return;
            }
            LinkTarget::Label(label) => {
                out.push(Run::Ref {
                    target: label.resolve().to_string(),
                });
                return;
            }
            _ => {
                collect_inline(&l.body, style, size, out);
                return;
            }
        }
    }

    if let Some(r) = content.to_packed::<RefElem>() {
        let target = r.target.resolve().to_string();
        // Initially treat all `RefElem` nodes as internal label references; bibliography
        // keys are promoted from `Ref` to `Cite` during the numbering pass.
        out.push(Run::Ref { target });
        return;
    }

    if let Some(c) = content.to_packed::<CiteElem>() {
        out.push(Run::Cite {
            key: c.key.resolve().to_string(),
        });
        return;
    }

    if let Some(eq) = content.to_packed::<EquationElem>()
        && !eq.block.get(StyleChain::default())
    {
        out.push(Run::InlineMath(convert_math(&eq.body)));
        return;
    }

    // Fallback for unhandled inline elements: preserve plain text.
    let fallback = content.plain_text();
    if !fallback.is_empty() {
        out.push(Run::Text {
            text: fallback.to_string(),
            style,
            size,
        });
    }
}

/// Coalesce adjacent text runs with identical formatting and font size.
fn merge_text(runs: &mut Vec<Run>) {
    let mut i = 0;
    while i + 1 < runs.len() {
        let (left, right) = runs.split_at_mut(i + 1);
        if let (
            Run::Text {
                text: t1,
                style: st1,
                size: s1,
            },
            Run::Text {
                text: t2,
                style: st2,
                size: s2,
            },
        ) = (&mut left[i], &mut right[0])
            && st1 == st2
            && s1 == s2
        {
            t1.push_str(t2);
            runs.remove(i + 1);
        } else {
            i += 1;
        }
    }
}

// ─── Tables ──────────────────────────────────────────────────────────────
