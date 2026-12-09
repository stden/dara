pub fn walk_document(root: &Content) -> Document {
    let mut doc = Document::default();
    let mut pending: Vec<Run> = Vec::new();
    walk_into(root, &mut doc.blocks, &mut pending, Align::Both);
    flush_pending(&mut pending, &mut doc.blocks, Align::Both);
    mark_appendix_headings(&mut doc);
    synthesize_heading_labels(&mut doc);
    split_where_explanations(&mut doc);
    merge_list_continuation_paragraphs(&mut doc);
    merge_adjacent_lists(&mut doc);
    normalize_list_punctuation(&mut doc);
    expand_cite_sentinels(&mut doc);
    doc
}

/// Разворачивает sentinel-токены `zzCITEMARKzz src-a,src-b zzCITEENDzz`,
/// которые [`crate::prep`] оставил в Run::Text вместо реальных вызовов
/// `#src(...)`. Каждый sentinel превращается в `Run::CiteGroup`.
///
/// Реализация — простой двухфазный сплит по строке. Не разносит sentinel'ы,
/// разрезанные между двумя соседними текстовыми runs (такого случая в
/// нашем препроцессинге не возникает — он работает на сыром тексте до
/// разбора Typst).
fn expand_cite_sentinels(doc: &mut Document) {
    for block in &mut doc.blocks {
        match block {
            Block::Paragraph { runs, .. } => expand_runs(runs),
            Block::Heading { runs, .. } => expand_runs(runs),
            Block::List { items, .. } => expand_list(items),
            Block::Table { rows, caption, .. } => {
                for row in rows {
                    for cell in row {
                        expand_runs(&mut cell.runs);
                    }
                }
                if let Some(c) = caption {
                    expand_runs(c);
                }
            }
            Block::Figure { caption, body, .. } => {
                if let Some(c) = caption {
                    expand_runs(c);
                }
                for inner in body {
                    expand_block_runs_recursive(inner);
                }
            }
            Block::BibItem(entry) => expand_runs(&mut entry.runs),
            _ => {}
        }
    }
}

fn expand_block_runs_recursive(block: &mut Block) {
    match block {
        Block::Paragraph { runs, .. } | Block::Heading { runs, .. } => expand_runs(runs),
        Block::List { items, .. } => expand_list(items),
        _ => {}
    }
}

fn expand_list(items: &mut Vec<crate::ir::ListItem>) {
    for item in items {
        expand_runs(&mut item.runs);
        expand_list(&mut item.children);
    }
}

fn expand_runs(runs: &mut Vec<Run>) {
    let mut i = 0;
    while i < runs.len() {
        let replacement = match &runs[i] {
            Run::Text { text, style, size }
                if text.contains(crate::prep::CITE_OPEN) =>
            {
                Some(split_text_for_cites(text, *style, *size))
            }
            Run::Hyperlink { url, body }
                if body.iter().any(|r| {
                    matches!(r, Run::Text { text, .. } if text.contains(crate::prep::CITE_OPEN))
                }) =>
            {
                // sentinel'ы внутри гиперссылок — экзотика, но обрабатываем
                // на всякий случай.
                let mut clone = body.clone();
                expand_runs(&mut clone);
                Some(vec![Run::Hyperlink {
                    url: url.clone(),
                    body: clone,
                }])
            }
            _ => None,
        };
        if let Some(new_runs) = replacement {
            let len = new_runs.len();
            runs.splice(i..=i, new_runs);
            i += len;
        } else {
            i += 1;
        }
    }
}

fn mark_appendix_headings(doc: &mut Document) {
    const APP_LETTERS: [&str; 11] = ["А", "Б", "В", "Г", "Д", "Е", "Ж", "И", "К", "Л", "М"];
    const APP_LABELS: [&str; 11] = ["a", "b", "v", "g", "d", "e", "zh", "i", "k", "l", "m"];

    let mut in_appendices = false;
    let mut appendix_idx = 0usize;
    let mut blocks = Vec::with_capacity(doc.blocks.len());
    for block in std::mem::take(&mut doc.blocks) {
        if let Block::Heading {
            level,
            runs,
            label,
            numbered,
        } = block
        {
            let text = runs_plain_text(&runs);
            if text.trim().to_uppercase() == "ПРИЛОЖЕНИЯ" {
                in_appendices = true;
                blocks.push(Block::Heading {
                    level,
                    runs,
                    label,
                    numbered: false,
                });
                continue;
            }

            if in_appendices && level == 2 {
                let (heading, title) =
                    appendix_heading_blocks(appendix_idx, &APP_LETTERS, &APP_LABELS, text, label);
                appendix_idx += 1;
                blocks.push(heading);
                blocks.push(title);
                continue;
            }

            // Любой level-1 заголовок ПОСЛЕ «ПРИЛОЖЕНИЯ» (кроме самого
            // «ПРИЛОЖЕНИЯ»), не являющийся «Приложение X», означает
            // секцию-после-приложений (например, авторские образцы или
            // отдельный раздел). Если этот режим не сбросить, последующие
            // level-2 заголовки будут ошибочно превращены в «Приложение N».
            if in_appendices && level == 1 && !text.trim().starts_with("Приложение") {
                in_appendices = false;
            }

            blocks.push(Block::Heading {
                level,
                runs,
                label,
                numbered,
            });
        } else {
            blocks.push(block);
        }
    }
    doc.blocks = blocks;
}

fn appendix_heading_blocks(
    appendix_idx: usize,
    letters: &[&str],
    labels: &[&str],
    title: String,
    label: Option<String>,
) -> (Block, Block) {
    let letter = letters
        .get(appendix_idx)
        .copied()
        .unwrap_or(letters[letters.len() - 1]);
    let suffix = labels
        .get(appendix_idx)
        .copied()
        .unwrap_or(labels[labels.len() - 1]);
    let heading = Block::Heading {
        level: 1,
        runs: vec![Run::text(format!("Приложение {letter}"))],
        label: label.or_else(|| Some(format!("appendix_{suffix}"))),
        numbered: false,
    };
    let title = Block::Paragraph {
        runs: vec![Run::text(title.trim().to_string())],
        align: Align::Center,
    };
    (heading, title)
}

fn split_where_explanations(doc: &mut Document) {
    let mut blocks = Vec::with_capacity(doc.blocks.len());
    for block in std::mem::take(&mut doc.blocks) {
        match block {
            Block::Paragraph { runs, align }
                if paragraph_starts_with_where(&runs)
                    && runs.iter().any(|r| matches!(r, Run::LineBreak)) =>
            {
                for part in split_runs_by_linebreak(runs) {
                    blocks.push(Block::Paragraph { runs: part, align });
                }
            }
            other => blocks.push(other),
        }
    }
    doc.blocks = blocks;
}

fn merge_list_continuation_paragraphs(doc: &mut Document) {
    let mut blocks: Vec<Block> = Vec::with_capacity(doc.blocks.len());
    for block in std::mem::take(&mut doc.blocks) {
        match block {
            Block::Paragraph { mut runs, align } => {
                if append_to_previous_open_list_item(&mut blocks, &mut runs) {
                    continue;
                }
                blocks.push(Block::Paragraph { runs, align });
            }
            other => blocks.push(other),
        }
    }
    doc.blocks = blocks;
}

fn append_to_previous_open_list_item(blocks: &mut [Block], runs: &mut Vec<Run>) -> bool {
    let Some(Block::List { items, .. }) = blocks.last_mut() else {
        return false;
    };
    let Some(item) = items.last_mut() else {
        return false;
    };
    if list_item_has_terminal_punctuation(item) {
        return false;
    }

    trim_run_text_edges(runs);
    if runs.is_empty() {
        return false;
    }
    if !item.runs.is_empty() {
        item.runs.push(Run::text(" "));
    }
    item.runs.append(runs);
    true
}

fn list_item_has_terminal_punctuation(item: &IrListItem) -> bool {
    matches!(
        runs_plain_text(&item.runs).chars().last(),
        Some('.' | ';' | '!' | '?')
    )
}

fn merge_adjacent_lists(doc: &mut Document) {
    let mut blocks: Vec<Block> = Vec::with_capacity(doc.blocks.len());
    for block in std::mem::take(&mut doc.blocks) {
        match block {
            Block::List { kind, mut items } => {
                if let Some(Block::List {
                    kind: prev_kind,
                    items: prev_items,
                }) = blocks.last_mut()
                    && *prev_kind == kind
                {
                    prev_items.append(&mut items);
                    continue;
                }
                blocks.push(Block::List { kind, items });
            }
            other => blocks.push(other),
        }
    }
    doc.blocks = blocks;
}

fn normalize_list_punctuation(doc: &mut Document) {
    for block in &mut doc.blocks {
        if let Block::List { items, .. } = block {
            normalize_list_items(items);
        }
    }
}

fn normalize_list_items(items: &mut [IrListItem]) {
    let last_index = items.len().saturating_sub(1);
    for (index, item) in items.iter_mut().enumerate() {
        normalize_list_items(&mut item.children);
        if !item.children.is_empty() || list_item_has_terminal_punctuation(item) {
            continue;
        }
        trim_run_text_edges(&mut item.runs);
        if item.runs.is_empty() {
            continue;
        }
        item.runs
            .push(Run::text(if index == last_index { "." } else { ";" }));
    }
}

fn paragraph_starts_with_where(runs: &[Run]) -> bool {
    runs_plain_text(runs).trim_start().starts_with("где:")
}

fn split_runs_by_linebreak(runs: Vec<Run>) -> Vec<Vec<Run>> {
    let mut out = Vec::new();
    let mut current = Vec::new();
    for run in runs {
        if matches!(run, Run::LineBreak) {
            push_trimmed_run_part(&mut out, &mut current);
        } else {
            current.push(run);
        }
    }
    push_trimmed_run_part(&mut out, &mut current);
    out
}

fn push_trimmed_run_part(out: &mut Vec<Vec<Run>>, current: &mut Vec<Run>) {
    trim_space_runs(current);
    if !current.is_empty() {
        out.push(std::mem::take(current));
    }
}

/// Разрезать строку с sentinel'ами на чередующиеся `Run::Text` и
/// `Run::CiteGroup`. Если sentinel закрыт некорректно — оставляем как
/// обычный текст (лучше показать «zzCITEMARKzz…», чем потерять контент).
fn split_text_for_cites(text: &str, style: TextStyle, size: Option<u32>) -> Vec<Run> {
    let open = crate::prep::CITE_OPEN;
    let close = crate::prep::CITE_CLOSE;
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(pos) = rest.find(open) {
        if pos > 0 {
            let head = &rest[..pos];
            if !head.is_empty() {
                out.push(Run::Text {
                    text: head.to_string(),
                    style,
                    size,
                });
            }
        }
        let after_open = &rest[pos + open.len()..];
        let Some(end) = after_open.find(close) else {
            out.push(Run::Text {
                text: rest[pos..].to_string(),
                style,
                size,
            });
            return out;
        };
        let payload = after_open[..end].trim();
        let keys: Vec<String> = payload
            .split(',')
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty())
            .collect();
        if !keys.is_empty() {
            out.push(Run::CiteGroup { keys });
        }
        rest = &after_open[end + close.len()..];
    }
    if !rest.is_empty() {
        out.push(Run::Text {
            text: rest.to_string(),
            style,
            size,
        });
    }
    out
}

/// Прописать каждому заголовку, у которого нет явной Typst-метки, синтетическую
/// (`vvedenie`, `chapter_1`, `para_1_2`, …). Метки нужны TOC-полю — без них
/// записи оглавления не могут быть гиперссылками и не получают PAGEREF
/// (Word при F9 заменит на нормальные `_Toc…`-bookmark’и, но до первого
/// обновления записи СОДЕРЖАНИЯ выглядят как обычный текст).
///
/// Имя синтетической метки повторяет соглашение Python-пайплайна
/// (`tools/typst2docx`), чтобы выходные DOCX-файлы были взаимозаменяемы.
fn synthesize_heading_labels(doc: &mut Document) {
    let mut chapter: u32 = 0;
    let mut section: u32 = 0;
    for block in &mut doc.blocks {
        if let Block::Heading {
            level,
            runs,
            label,
            numbered,
        } = block
        {
            if label.is_some() {
                // У главы есть явная метка — обновим только счётчики.
                if *level == 1 && *numbered {
                    chapter += 1;
                    section = 0;
                } else if *level == 2 && *numbered && chapter > 0 {
                    section += 1;
                }
                continue;
            }
            let text = runs_plain_text(runs);
            let synth = match (*level, *numbered) {
                (1, true) => {
                    chapter += 1;
                    section = 0;
                    Some(format!("chapter_{chapter}"))
                }
                (2, true) if chapter > 0 => {
                    section += 1;
                    Some(format!("para_{chapter}_{section}"))
                }
                (1, false) => service_heading_slug(&text),
                _ => None,
            };
            if let Some(name) = synth {
                *label = Some(name);
            }
        }
    }
}

/// Перевод стандартных «служебных» заголовков ВКР в латинский bookmark-id.
/// Делегирует `ServiceHeadingKind::bookmark_slug` (helpers.rs): один
/// источник истины для набора служебных заголовков и их идентификаторов.
fn service_heading_slug(text: &str) -> Option<String> {
    ServiceHeadingKind::from_text(text)
        .and_then(ServiceHeadingKind::bookmark_slug)
        .map(str::to_string)
}

