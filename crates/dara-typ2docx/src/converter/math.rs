pub fn convert_math(content: &Content) -> MathNode {
    if let Some(seq) = content.to_packed::<SequenceElem>() {
        let mut items = Vec::new();
        for child in &seq.children {
            push_math(child, &mut items);
        }
        return MathNode::Row(items);
    }
    let mut items = Vec::new();
    push_math(content, &mut items);
    match <Vec<MathNode> as TryInto<[MathNode; 1]>>::try_into(items) {
        Ok([only]) => only,
        Err(items) => MathNode::Row(items),
    }
}

fn push_math(content: &Content, out: &mut Vec<MathNode>) {
    if let Some(f) = content.to_packed::<FracElem>() {
        out.push(MathNode::Frac(
            Box::new(convert_math(&f.num)),
            Box::new(convert_math(&f.denom)),
        ));
        return;
    }

    if let Some(a) = content.to_packed::<AttachElem>() {
        let base = Box::new(convert_math(&a.base));
        let bottom =
            a.b.as_option()
                .as_ref()
                .and_then(|opt| opt.as_ref())
                .map(|c| Box::new(convert_math(c)));
        let top =
            a.t.as_option()
                .as_ref()
                .and_then(|opt| opt.as_ref())
                .map(|c| Box::new(convert_math(c)));
        out.push(match (bottom, top) {
            (Some(b), Some(t)) => MathNode::SubSup(base, b, t),
            (Some(b), None) => MathNode::Sub(base, b),
            (None, Some(t)) => MathNode::Sup(base, t),
            (None, None) => *base,
        });
        return;
    }

    if let Some(r) = content.to_packed::<RootElem>() {
        let degree = r
            .index
            .as_option()
            .as_ref()
            .and_then(|opt| opt.as_ref())
            .map(|c| Box::new(convert_math(c)));
        out.push(MathNode::Root {
            degree,
            radicand: Box::new(convert_math(&r.radicand)),
        });
        return;
    }

    if let Some(l) = content.to_packed::<LrElem>() {
        let body = &l.body;
        let mut parts: Vec<Content> = Vec::new();
        if let Some(seq) = body.to_packed::<SequenceElem>() {
            parts.extend(seq.children.iter().cloned());
        } else {
            parts.push(body.clone());
        }
        match parts.as_slice() {
            [open_elem, middle_elems @ .., close_elem] => {
                let open = open_elem.plain_text().to_string();
                let close = close_elem.plain_text().to_string();
                let middle = Content::sequence(middle_elems.iter().cloned());
                out.push(MathNode::Delim {
                    open,
                    close,
                    body: Box::new(convert_math(&middle)),
                });
            }
            // Один элемент: открывающий/закрывающий разделитель не выделить —
            // выводим содержимое как есть, не роняя структуру в plain_text().
            [only] => out.push(convert_math(only)),
            // Пустой lr() — ничего не выводим.
            [] => {}
        }
        return;
    }

    if let Some(p) = content.to_packed::<PrimesElem>() {
        out.push(MathNode::Sym("\u{2032}".repeat(p.count)));
        return;
    }

    if let Some(t) = content.to_packed::<TextElem>() {
        classify_text(&t.text, out);
        return;
    }

    if content.is::<SpaceElem>() {
        out.push(MathNode::Space);
        return;
    }

    if let Some(seq) = content.to_packed::<SequenceElem>() {
        for child in &seq.children {
            push_math(child, out);
        }
        return;
    }

    let text = content.plain_text();
    if !text.is_empty() {
        classify_text(&text, out);
    }
}

fn classify_text(text: &str, out: &mut Vec<MathNode>) {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        if !text.is_empty() {
            out.push(MathNode::Space);
        }
        return;
    }

    let mut chars = trimmed.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if matches!(
            c,
            '=' | '+' | '-' | '<' | '>' | ',' | ';' | '.' | '·' | '×' | '±'
        ) {
            out.push(MathNode::Sym(c.to_string()));
            return;
        }
        if c.is_ascii_digit() {
            out.push(MathNode::Number(trimmed.to_string()));
            return;
        }
        if c.is_alphabetic() {
            out.push(MathNode::Ident(trimmed.to_string()));
            return;
        }
    }

    if trimmed
        .chars()
        .all(|c| c.is_ascii_digit() || c == '.' || c == ',')
    {
        out.push(MathNode::Number(trimmed.to_string()));
        return;
    }

    if let Some(sym) = math_handler::symbol_lookup(trimmed) {
        out.push(MathNode::Sym(sym.to_string()));
        return;
    }

    if math_handler::is_known_function(trimmed) {
        out.push(MathNode::Func(trimmed.to_string()));
        return;
    }

    if trimmed.chars().all(|c| c.is_alphabetic()) {
        out.push(MathNode::Ident(trimmed.to_string()));
        return;
    }

    for c in trimmed.chars() {
        if c.is_ascii_digit() {
            out.push(MathNode::Number(c.to_string()));
        } else if c.is_alphabetic() {
            out.push(MathNode::Ident(c.to_string()));
        } else if !c.is_whitespace() {
            out.push(MathNode::Sym(c.to_string()));
        } else {
            out.push(MathNode::Space);
        }
    }
}

