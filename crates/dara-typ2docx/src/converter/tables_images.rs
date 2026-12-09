fn extract_table(table: &TableElem, caption: Option<Vec<Run>>, label: Option<String>) -> Block {
    let columns_value = table.columns.get_cloned(StyleChain::default());
    let columns = columns_value.0.len().max(1);

    // Строим Vec<ColSpec> из Typst-спецификаций ширин столбцов.
    // Sizing::Auto  → ColSpec::Auto
    // Sizing::Fr(f) → ColSpec::Fraction(f.get() as f32)
    // Sizing::Rel(r) → ColSpec::Fixed((r.abs.abs.to_pt() * 20.0).round() as u32) — только абсолютная часть;
    //                  если абсолютная часть нулевая (чисто относительная, например 50%),
    //                  используем Auto как запасной вариант.
    let col_specs_raw = col_specs_from_sizing(&columns_value.0, columns);

    // Если все столбцы — Auto (что бывает при integer-форме `columns: 4` или
    // явном `columns: (auto,)*N`), приводим к равным долям Fraction(1.0).
    // Это согласуется с ожиданием «таблица растягивается на ширину страницы»:
    // чисто контентная ширина для многоколонных таблиц приводила к узким
    // столбцам, в которых даже короткие слова («Год», «ДТП») ломались
    // посимвольно («Г / о / д»), а числа «10 396» — между разрядами.
    // Для одноколонных таблиц поведение Auto сохраняется.
    let col_specs: Vec<ColSpec> = if col_specs_raw.len() >= 2
        && col_specs_raw.iter().all(|c| matches!(c, ColSpec::Auto))
    {
        vec![ColSpec::Fraction(1.0); col_specs_raw.len()]
    } else {
        col_specs_raw
    };

    // Получаем выравнивание колонок: для статических вариантов
    // `Celled::Value`/`Celled::Array` выводим без обращения к engine;
    // для функций используем left по умолчанию (динамическое выравнивание
    // редко применяется в ВКР и не критично для DOCX).
    let align_value = table.align.get_cloned(StyleChain::default());
    let column_aligns: Vec<Align> = (0..columns)
        .map(|i| match &align_value {
            typst_library::layout::Celled::Value(v) => v
                .as_ref()
                .custom()
                .copied()
                .and_then(align_from)
                .unwrap_or(Align::Left),
            typst_library::layout::Celled::Array(arr) => arr
                .get(i % arr.len().max(1))
                .and_then(|s| s.as_ref().custom().copied())
                .and_then(align_from)
                .unwrap_or(Align::Left),
            typst_library::layout::Celled::Func(_) => Align::Left,
        })
        .collect();

    let mut cells: Vec<Vec<Run>> = Vec::new();
    for child in &table.children {
        match child {
            TableChild::Item(TableItem::Cell(cell)) => {
                cells.push(runs_from_inline(&cell.body));
            }
            TableChild::Header(hdr) => {
                for item in &hdr.children {
                    if let TableItem::Cell(cell) = item {
                        cells.push(runs_from_inline(&cell.body));
                    }
                }
            }
            TableChild::Footer(ftr) => {
                for item in &ftr.children {
                    if let TableItem::Cell(cell) = item {
                        cells.push(runs_from_inline(&cell.body));
                    }
                }
            }
            _ => {}
        }
    }

    let mut rows: Vec<Vec<TableCell>> = Vec::new();
    let mut buf: Vec<TableCell> = Vec::new();
    for c in cells {
        let col = buf.len();
        buf.push(TableCell {
            runs: c,
            align: column_aligns.get(col).copied().unwrap_or(Align::Left),
        });
        if buf.len() == columns {
            rows.push(std::mem::take(&mut buf));
        }
    }
    if !buf.is_empty() {
        while buf.len() < columns {
            buf.push(TableCell {
                runs: Vec::new(),
                align: Align::Left,
            });
        }
        rows.push(buf);
    }

    Block::Table {
        header: if rows.len() >= 2 {
            TableHeader::Present
        } else {
            TableHeader::Absent
        },
        borders: TableBorders::Visible,
        columns: col_specs,
        rows,
        caption,
        label,
        number: None,
    }
}

/// Аналог `extract_table`, но для `GridElem`. Главные отличия:
///   * нет header-строки (grid — это просто верстка), `has_header = false`;
///   * границы не рисуются (`borders = false`);
///   * не бывает caption/label (они у фигур, не у grid).
fn extract_grid(grid: &GridElem) -> Block {
    let columns_value = grid.columns.get_cloned(StyleChain::default());
    let columns = columns_value.0.len().max(1);
    let col_specs = col_specs_from_sizing(&columns_value.0, columns);

    let mut cells: Vec<Vec<Run>> = Vec::new();
    for child in &grid.children {
        match child {
            GridChild::Item(GridItem::Cell(cell)) => {
                cells.push(grid_cell_runs(cell));
            }
            GridChild::Header(hdr) => {
                for item in &hdr.children {
                    if let GridItem::Cell(cell) = item {
                        cells.push(grid_cell_runs(cell));
                    }
                }
            }
            GridChild::Footer(ftr) => {
                for item in &ftr.children {
                    if let GridItem::Cell(cell) = item {
                        cells.push(grid_cell_runs(cell));
                    }
                }
            }
            // HLine/VLine у нас не отрисовываются — границы в OOXML всё равно
            // выключены для layout-grid'а.
            _ => {}
        }
    }

    let mut rows: Vec<Vec<TableCell>> = Vec::new();
    let mut buf: Vec<TableCell> = Vec::new();
    for c in cells {
        buf.push(TableCell {
            runs: c,
            align: Align::Left,
        });
        if buf.len() == columns {
            rows.push(std::mem::take(&mut buf));
        }
    }
    if !buf.is_empty() {
        while buf.len() < columns {
            buf.push(TableCell {
                runs: Vec::new(),
                align: Align::Left,
            });
        }
        rows.push(buf);
    }

    Block::Table {
        header: TableHeader::Absent,
        borders: TableBorders::Hidden,
        columns: col_specs,
        rows,
        caption: None,
        label: None,
        number: None,
    }
}

fn col_specs_from_sizing(
    sizes: &[typst_library::layout::Sizing],
    columns: usize,
) -> Vec<ColSpec> {
    if sizes.is_empty() {
        return vec![ColSpec::Auto; columns.max(1)];
    }

    sizes
        .iter()
        .map(|s| match s {
            typst_library::layout::Sizing::Auto => ColSpec::Auto,
            typst_library::layout::Sizing::Fr(f) => ColSpec::Fraction(f.get() as f32),
            typst_library::layout::Sizing::Rel(r) => {
                // r.abs — это Length { abs: Abs, em: Em }.
                // Берём только абсолютную часть (Abs.to_pt() → f64).
                let pt = r.abs.abs.to_pt();
                if pt > 0.0 {
                    ColSpec::Fixed((pt * 20.0).round() as u32)
                } else {
                    // Чисто относительная ширина (50% без pt) → Auto.
                    ColSpec::Auto
                }
            }
        })
        .collect()
}

/// Содержимое ячейки grid может быть произвольным блочным контентом
/// (например, внутри cell сидит `box(stroke: ..., [текст]))`). Мы
/// разворачиваем его в плоский `Vec<Run>` — для DOCX этого достаточно;
/// сложные «карточки с рамкой» теряют рамку, но сохраняют текст.
fn grid_cell_runs(cell: &typst::foundations::Packed<GridCell>) -> Vec<Run> {
    runs_from_inline(&cell.body)
}

fn block_contains_image(block: &Block) -> bool {
    match block {
        // Flowchart рассматривается как графическое содержимое figure'а:
        // без этого `#figure(блок-схема(...), caption: [...])` уехал бы
        // обратно в `collect_image_blocks` и потерял шейпы.
        Block::Image { .. } | Block::Flowchart(_) => true,
        Block::Figure { body, .. } => body.iter().any(block_contains_image),
        _ => false,
    }
}

fn collect_image_blocks(content: &Content, out: &mut Vec<Block>) {
    if let Some(img) = content.to_packed::<ImageElem>() {
        out.push(image_block(img));
        return;
    }

    if let Some(seq) = content.to_packed::<SequenceElem>() {
        for child in &seq.children {
            collect_image_blocks(child, out);
        }
        return;
    }

    if let Some(styled) = content.to_packed::<StyledElem>() {
        collect_image_blocks(&styled.child, out);
        return;
    }

    if let Some(link) = content.to_packed::<LinkElem>() {
        collect_image_blocks(&link.body, out);
        return;
    }

    if let Some(block) = content.to_packed::<BlockElem>() {
        if let Some(BlockBody::Content(body)) =
            block.body.as_option().as_ref().and_then(|opt| opt.as_ref())
        {
            collect_image_blocks(body, out);
        }
        return;
    }

    if let Some(pad) = content.to_packed::<PadElem>() {
        collect_image_blocks(&pad.body, out);
        return;
    }

    if let Some(box_elem) = content.to_packed::<BoxElem>() {
        if let Some(body) = box_elem
            .body
            .as_option()
            .as_ref()
            .and_then(|opt| opt.as_ref())
        {
            collect_image_blocks(body, out);
        }
        return;
    }

    if let Some(stack) = content.to_packed::<StackElem>() {
        for child in &stack.children {
            if let StackChild::Block(body) = child {
                collect_image_blocks(body, out);
            }
        }
        return;
    }

    if let Some(grid) = content.to_packed::<GridElem>() {
        for child in &grid.children {
            match child {
                GridChild::Item(GridItem::Cell(cell)) => collect_image_blocks(&cell.body, out),
                GridChild::Header(hdr) => {
                    for item in &hdr.children {
                        if let GridItem::Cell(cell) = item {
                            collect_image_blocks(&cell.body, out);
                        }
                    }
                }
                GridChild::Footer(ftr) => {
                    for item in &ftr.children {
                        if let GridItem::Cell(cell) = item {
                            collect_image_blocks(&cell.body, out);
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

fn image_block(img: &typst::foundations::Packed<ImageElem>) -> Block {
    let (source_path, extension) =
        image_source_info(&img.source.source, img.source.derived.data.as_slice());
    let raw_bytes = img.source.derived.data.to_vec();
    // Идентичная логика SVG → PNG, как в основной ветке `walk_into`.
    // Дубль оправдан, потому что `image_block` вызывается из
    // `collect_image_blocks` — параллельной фазы обхода figures.
    let (final_extension, final_bytes) = if extension == "svg" {
        match crate::svg_raster::svg_to_png(&raw_bytes) {
            Ok(png) => ("png".to_string(), png),
            Err(err) => {
                let msg = format!(
                    "SVG → PNG не удалась для {source_path}: {err:#}; оставляю исходный SVG"
                );
                log::warn!("{msg}");
                (extension, raw_bytes)
            }
        }
    } else {
        (extension, raw_bytes)
    };
    Block::Image {
        source_path,
        alt: img
            .alt
            .as_option()
            .as_ref()
            .and_then(|opt| opt.as_ref())
            .map(|e| e.to_string()),
        extension: final_extension,
        bytes: final_bytes,
    }
}

// ─── Math: Content → MathNode ────────────────────────────────────────────
