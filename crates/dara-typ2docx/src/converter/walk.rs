// ─────────────────────────────────────────────────────────────────────────────
// converter/walk.rs — walk the Typst Content tree and assemble the IR.
//
// Pre-layout Typst emits a flat inline stream (`TextElem`, `SpaceElem`, `ParbreakElem`)
// rather than `ParElem` blocks, so `pending` accumulates inline runs until a paragraph
// break or block element triggers `flush_pending`. Companion helpers live in sibling
// `converter/*.rs` files included into `converter.rs`.
// ─────────────────────────────────────────────────────────────────────────────

/// Primary recursive traversal lowering Typst `Content` into IR blocks.
fn walk_into(content: &Content, out: &mut Vec<Block>, pending: &mut Vec<Run>, align: Align) {
    // Expand sequence.
    if let Some(seq) = content.to_packed::<SequenceElem>() {
        for child in &seq.children {
            walk_into(child, out, pending, align);
        }
        return;
    }

    // `#text(size:/weight:)` on the title page wraps plain inline content in
    // StyledElem. Keep those styles in runs; only structural wrappers stay
    // transparent so paragraph breaks/headings/tables remain real blocks.
    if let Some(styled) = content.to_packed::<StyledElem>() {
        if has_structural_blocks(&styled.child) {
            walk_into(&styled.child, out, pending, align);
        } else {
            collect_inline(content, TextStyle::Normal, None, pending);
        }
        return;
    }

    // Parbreak ends the current paragraph.
    if content.is::<ParbreakElem>() {
        flush_pending(pending, out, align);
        return;
    }

    // PageBreak emits an explicit page-break block.
    if content.is::<PagebreakElem>() {
        flush_pending(pending, out, align);
        out.push(Block::PageBreak);
        return;
    }

    // AlignElem sets horizontal alignment for its inner body.
    if let Some(a) = content.to_packed::<AlignElem>() {
        flush_pending(pending, out, align);
        let inner_align = align_from(a.alignment.get(StyleChain::default())).unwrap_or(align);
        let mut inner_pending = Vec::new();
        walk_into(&a.body, out, &mut inner_pending, inner_align);
        flush_pending(&mut inner_pending, out, inner_align);
        return;
    }

    // ── Block elements: flush inline buffer and emit block ──────────────

    if let Some(h) = content.to_packed::<HeadingElem>() {
        flush_pending(pending, out, align);
        let level = h.resolve_level(StyleChain::default()).get().min(6) as u8;
        let mut runs = runs_from_inline(&h.body);
        let heading_text = runs_plain_text(&runs);
        let label = content.label().map(|l| l.resolve().to_string());
        // `h.numbering.as_option()` distinguishes unset (`None` -> apply level/service
        // heuristic), explicit `Some(None)` (`numbering: none`), and explicit templates.
        let numbered = match h.numbering.as_option() {
            Some(Some(_)) => true,
            Some(None) => false,
            None => (level == 1 && !is_service_heading(&heading_text)) || level == 2,
        };
        if level == 1 {
            // Expand cite sentinels BEFORE uppercasing so `zzCITEMARKzz` does not turn
            // into `ZZCITEMARKZZ` and miss later post-processing expansion.
            expand_runs(&mut runs);
            uppercase_text_runs(&mut runs);
        }
        out.push(Block::Heading {
            level,
            runs,
            label,
            numbered,
        });
        return;
    }

    if let Some(p) = content.to_packed::<ParElem>() {
        flush_pending(pending, out, align);
        let runs = runs_from_inline(&p.body);
        if !runs.is_empty() {
            out.push(Block::Paragraph { runs, align });
        }
        return;
    }

    if let Some(l) = content.to_packed::<ListElem>() {
        flush_pending(pending, out, align);
        let items = l
            .children
            .iter()
            .map(|it| build_list_item(&it.body))
            .collect();
        out.push(Block::List {
            kind: ListKind::Unordered,
            items,
        });
        return;
    }

    if let Some(l) = content.to_packed::<EnumElem>() {
        flush_pending(pending, out, align);
        let items = l
            .children
            .iter()
            .map(|it| build_list_item(&it.body))
            .collect();
        out.push(Block::List {
            kind: ListKind::Ordered,
            items,
        });
        return;
    }

    if let Some(l) = content.to_packed::<TermsElem>() {
        flush_pending(pending, out, align);
        let items = l
            .children
            .iter()
            .map(|it| {
                let mut runs = runs_from_inline(&it.term);
                runs.push(Run::text(" — "));
                runs.extend(runs_from_inline(&it.description));
                IrListItem {
                    runs,
                    children: Vec::new(),
                    child_list_kind: None,
                }
            })
            .collect();
        out.push(Block::List {
            kind: ListKind::Unordered,
            items,
        });
        return;
    }

    // Standalone ListItem / EnumItem / TermItem at block level.
    if let Some(it) = content.to_packed::<ListItem>() {
        flush_pending(pending, out, align);
        let item = build_list_item(&it.body);
        append_list_item(out, ListKind::Unordered, item);
        return;
    }
    if let Some(it) = content.to_packed::<EnumItem>() {
        flush_pending(pending, out, align);
        let item = build_list_item(&it.body);
        append_list_item(out, ListKind::Ordered, item);
        return;
    }
    if let Some(it) = content.to_packed::<TermItem>() {
        flush_pending(pending, out, align);
        let mut runs = runs_from_inline(&it.term);
        runs.push(Run::text(" — "));
        runs.extend(runs_from_inline(&it.description));
        append_list_item(
            out,
            ListKind::Unordered,
            IrListItem {
                runs,
                children: Vec::new(),
                child_list_kind: None,
            },
        );
        return;
    }

    // Equation: block-level -> dedicated block; inline -> push to pending runs.
    if let Some(eq) = content.to_packed::<EquationElem>() {
        let is_block = eq.block.get(StyleChain::default());
        let math = convert_math(&eq.body);
        if is_block {
            flush_pending(pending, out, align);
            let label = content.label().map(|l| l.resolve().to_string());
            out.push(Block::Equation {
                math,
                label,
                number: None,
            });
        } else {
            pending.push(Run::InlineMath(math));
        }
        return;
    }

    if let Some(fig) = content.to_packed::<FigureElem>() {
        flush_pending(pending, out, align);
        let caption = fig
            .caption
            .get_cloned(StyleChain::default())
            .as_ref()
            .map(|cap| runs_from_inline(&cap.body));
        let label = content.label().map(|l| l.resolve().to_string());
        // `#figure(kind: table, body)` stays a table even when wrapped in `text()`/`align()`/`box()`.
        if let Some(t) = find_table_in_content(&fig.body) {
            out.push(extract_table(t, caption, label));
            return;
        }
        let mut body = Vec::new();
        let mut inner_pending = Vec::new();
        walk_into(&fig.body, &mut body, &mut inner_pending, align);
        flush_pending(&mut inner_pending, &mut body, align);
        if !body.iter().any(block_contains_image) {
            let mut images = Vec::new();
            collect_image_blocks(&fig.body, &mut images);
            if !images.is_empty() {
                body = images;
            }
        }
        out.push(Block::Figure {
            caption,
            body,
            label,
            number: None,
        });
        return;
    }

    if let Some(t) = content.to_packed::<TableElem>() {
        flush_pending(pending, out, align);
        out.push(extract_table(t, None, None));
        return;
    }

    // Flowchart metadata block emits native DrawingML shapes; other metadata stays hidden.
    if let Some(m) = content.to_packed::<MetadataElem>() {
        if let Some(spec) = flowchart_from_metadata_value(&m.value) {
            flush_pending(pending, out, align);
            out.push(Block::Flowchart(spec));
        }
        return;
    }

    // `#grid(...)` represents a borderless layout table (no borders or header row).
    if let Some(g) = content.to_packed::<GridElem>() {
        flush_pending(pending, out, align);
        out.push(extract_grid(g));
        return;
    }

    // Table of contents: `#outline(...)` lowers into `Block::Toc` for Word TOC fields.
    if let Some(o) = content.to_packed::<OutlineElem>() {
        flush_pending(pending, out, align);
        let title_runs = match o.title.get_cloned(StyleChain::default()) {
            typst::foundations::Smart::Custom(Some(c)) => runs_from_inline(&c),
            // `auto` -> default localized TOC heading; `none` -> omitted.
            typst::foundations::Smart::Auto => vec![Run::text("Содержание")],
            typst::foundations::Smart::Custom(None) => Vec::new(),
        };
        let depth = o
            .depth
            .get(StyleChain::default())
            .map(|d| d.get().min(6) as u8)
            .unwrap_or(3);
        out.push(Block::Toc { title_runs, depth });
        return;
    }

    if let Some(img) = content.to_packed::<ImageElem>() {
        flush_pending(pending, out, align);
        out.push(image_block(img));
        return;
    }

    if content.is::<LineElem>() {
        flush_pending(pending, out, align);
        out.push(Block::HorizontalRule);
        return;
    }

    // Transparent wrappers: recurse into their child body.
    if let Some(block) = content.to_packed::<BlockElem>() {
        if let Some(BlockBody::Content(body)) =
            block.body.as_option().as_ref().and_then(|opt| opt.as_ref())
        {
            walk_into(body, out, pending, align);
        }
        return;
    }
    if let Some(pad) = content.to_packed::<PadElem>() {
        walk_into(&pad.body, out, pending, align);
        return;
    }
    if let Some(box_elem) = content.to_packed::<BoxElem>() {
        if let Some(body) = box_elem
            .body
            .as_option()
            .as_ref()
            .and_then(|opt| opt.as_ref())
        {
            walk_into(body, out, pending, align);
        }
        return;
    }

    // `stack(...)` vertical/horizontal layout: walk block children so nested grids/tables
    // (such as multi-panel figures) are preserved as structural blocks.
    if let Some(stack) = content.to_packed::<StackElem>() {
        for child in &stack.children {
            if let StackChild::Block(body) = child {
                walk_into(body, out, pending, align);
            }
        }
        return;
    }

    // Rare block-level hyperlink: collect inline.
    if content.to_packed::<LinkElem>().is_some() {
        collect_inline(content, TextStyle::Normal, None, pending);
        return;
    }

    // ── Everything else is inline; accumulate in `pending` ───────────────
    collect_inline(content, TextStyle::Normal, None, pending);
}

/// Flush accumulated inline runs as a `Block::Paragraph` when non-empty.
fn flush_pending(pending: &mut Vec<Run>, out: &mut Vec<Block>, align: Align) {
    if pending.is_empty() {
        return;
    }
    let mut runs = std::mem::take(pending);
    merge_text(&mut runs);
    trim_space_runs(&mut runs);
    if !runs.is_empty() {
        out.push(Block::Paragraph { runs, align });
    }
}
