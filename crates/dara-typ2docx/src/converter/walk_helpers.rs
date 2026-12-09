/// Распаковывает контент через типовые обёртки (`text()` → `StyledElem`,
/// `align(...)` → `AlignElem`, sequence, `block(...)`) и возвращает
/// первую найденную `TableElem`.
fn find_table_in_content(content: &Content) -> Option<&typst::model::TableElem> {
    if let Some(t) = content.to_packed::<TableElem>() {
        return Some(t);
    }
    if let Some(styled) = content.to_packed::<StyledElem>() {
        return find_table_in_content(&styled.child);
    }
    if let Some(seq) = content.to_packed::<SequenceElem>() {
        return seq.children.iter().find_map(find_table_in_content);
    }
    if let Some(a) = content.to_packed::<AlignElem>() {
        return find_table_in_content(&a.body);
    }
    if let Some(block) = content.to_packed::<BlockElem>()
        && let Some(BlockBody::Content(body)) =
            block.body.as_option().as_ref().and_then(|opt| opt.as_ref())
    {
        return find_table_in_content(body);
    }
    None
}

/// Block-уровневая формула (`$ ... $` в display-режиме) — структурный блок,
/// который нельзя ронять в `collect_inline` (там она схлопывается в
/// `plain_text()` без OMML и теряет `<label>`). Inline-формула структурной не
/// считается.
fn is_block_equation(content: &Content) -> bool {
    content
        .to_packed::<EquationElem>()
        .is_some_and(|eq| eq.block.get(StyleChain::default()))
}

fn has_structural_blocks(content: &Content) -> bool {
    if content.is::<ParbreakElem>()
        || content.is::<PagebreakElem>()
        || content.is::<HeadingElem>()
        || content.is::<ParElem>()
        || content.is::<ListElem>()
        || content.is::<EnumElem>()
        || content.is::<TermsElem>()
        || content.is::<FigureElem>()
        || content.is::<TableElem>()
        || content.is::<GridElem>()
        || content.is::<ImageElem>()
        || content.is::<LineElem>()
        // Блочная формула и метаданные блок-схемы тоже структурные: иначе
        // `#text(...)[ $...$ <eq> ]` / styled-обёртка над `#блок-схема(...)`
        // теряют OMML/шейпы и метку (см. converter/inline.rs, walk.rs).
        || content.is::<MetadataElem>()
        || is_block_equation(content)
    {
        return true;
    }
    if let Some(seq) = content.to_packed::<SequenceElem>() {
        return seq.children.iter().any(has_structural_blocks);
    }
    if let Some(styled) = content.to_packed::<StyledElem>() {
        return has_structural_blocks(&styled.child);
    }
    if let Some(a) = content.to_packed::<AlignElem>() {
        return has_structural_blocks(&a.body);
    }
    if let Some(block) = content.to_packed::<BlockElem>()
        && let Some(BlockBody::Content(body)) =
            block.body.as_option().as_ref().and_then(|opt| opt.as_ref())
    {
        return has_structural_blocks(body);
    }
    if let Some(pad) = content.to_packed::<PadElem>() {
        return has_structural_blocks(&pad.body);
    }
    if let Some(box_elem) = content.to_packed::<BoxElem>()
        && let Some(body) = box_elem
            .body
            .as_option()
            .as_ref()
            .and_then(|opt| opt.as_ref())
    {
        return has_structural_blocks(body);
    }
    if let Some(stack) = content.to_packed::<StackElem>() {
        return stack.children.iter().any(|child| match child {
            StackChild::Block(body) => has_structural_blocks(body),
            StackChild::Spacing(_) => false,
        });
    }
    false
}

/// Подклеить пункт к последнему Block::List подходящего типа.
fn append_list_item(out: &mut Vec<Block>, kind: ListKind, item: IrListItem) {
    if let Some(Block::List {
        kind: list_kind,
        items,
        ..
    }) = out.last_mut()
        && *list_kind == kind
    {
        items.push(item);
        return;
    }
    out.push(Block::List {
        kind,
        items: vec![item],
    });
}

/// Собрать ListItem из тела `ListItem`/`EnumItem`.
fn build_list_item(body: &Content) -> IrListItem {
    let mut blocks = Vec::new();
    let mut pending = Vec::new();
    walk_into(body, &mut blocks, &mut pending, Align::Both);
    flush_pending(&mut pending, &mut blocks, Align::Both);

    let mut runs: Vec<Run> = Vec::new();
    let mut children: Vec<IrListItem> = Vec::new();
    let mut child_list_kind: Option<ListKind> = None;
    for b in blocks {
        match b {
            Block::Paragraph { runs: r, .. } => {
                if !runs.is_empty() {
                    runs.push(Run::LineBreak);
                }
                runs.extend(r);
            }
            Block::List { kind, items, .. } => {
                if child_list_kind.is_none() {
                    child_list_kind = Some(kind);
                }
                children.extend(items);
            }
            _ => {}
        }
    }
    IrListItem {
        runs,
        children,
        child_list_kind,
    }
}
