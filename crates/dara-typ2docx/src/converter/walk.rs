// ─────────────────────────────────────────────────────────────────────────────
// converter/walk.rs — обход Typst Content-дерева и сборка IR.
//
// Архитектура
// -----------
// Файл — это одна большая функция-диспетчер `walk_into` плюс пара хелперов
// (`flush_pending`, `find_table_in_content`, `has_structural_blocks`,
// `append_list_item`, `build_list_item`). Все остальные специализированные
// сборщики (inline, math, tables/images, bibliography) лежат в соседних
// `converter/*.rs` и подключены через `include!` в `converter.rs` — поэтому
// у них общий неймспейс модуля, без `pub` и `use crate::converter::…`.
//
// Почему `pending`-буфер на каждом уровне рекурсии
// -----------------------------------------------
// На стадии pre-layout (eval, без `typst::compile`) Typst не группирует
// текст в абзацы: `ParElem` отсутствует, есть лишь плоский поток TextElem +
// SpaceElem + ParbreakElem. Мы накапливаем встречаемые runs в `pending`, и
// при первом «триггере конца абзаца» (Parbreak, заголовок, таблица,
// pagebreak, …) сбрасываем буфер вызовом `flush_pending`. Это позволяет
// нативно поддерживать смешение «текст + inline-формула + ссылка + текст»
// без специальной группировки на стороне Typst.
//
// Почему длинный if-каскад, а не visitor-трейт
// -------------------------------------------
// Typst-API даёт `Content::to_packed::<T>()` — попытку даункастинга к
// конкретному типу. Visitor-трейт всё равно свёлся бы к `match` по
// type-id; цена дополнительной абстракции выше пользы (Rule of Three —
// `walk_into` единственный обходчик в проекте). Порядок веток важен:
// сначала структурные обёртки (`SequenceElem`, `StyledElem` без блоков,
// `Parbreak`, `Pagebreak`, `AlignElem`), потом конкретные блочные
// элементы, и в самом конце — fallback в `collect_inline`.
//
// Решения, которые легко не заметить
// ---------------------------------
// * `StyledElem` с inline-стилями (`#text(size: 30pt, ...)` на титульном
//   листе) — НЕ прозрачный контейнер: рекурсивный обход потерял бы
//   `text(size:)`, поэтому при отсутствии вложенных структурных блоков
//   мы спускаемся через `collect_inline`, который аккуратно протаскивает
//   стили в `Run::Text { size, … }`.
// * `FigureElem(kind: table, …)` с body, обёрнутым в `text()` / `align()`
//   / `box()` для landscape-форматирования, без `find_table_in_content`
//   падал в `Block::Figure` с подписью «Рисунок …» вместо «Таблица …».
// * `StackElem` обязательно обходить отдельно: типичный приём
//   `figure(stack(grid, grid, grid))` для flowchart-ов терял все
//   вложенные `grid` без этой ветки.
// ─────────────────────────────────────────────────────────────────────────────

/// Главный рекурсивный проход.
///
/// На pre-layout-стадии Typst текст живёт плоским потоком: TextElem, SpaceElem,
/// ParbreakElem, а явных ParElem нет (они возникают только в layout). Поэтому
/// мы аккумулируем inline-контент в `pending`, а при встрече Parbreak или
/// блочного элемента сбрасываем накопленное как абзац.
fn walk_into(content: &Content, out: &mut Vec<Block>, pending: &mut Vec<Run>, align: Align) {
    // Разворачиваем sequence.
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

    // Parbreak → конец текущего абзаца.
    if content.is::<ParbreakElem>() {
        flush_pending(pending, out, align);
        return;
    }

    // PageBreak — отдельный блок-маркер.
    if content.is::<PagebreakElem>() {
        flush_pending(pending, out, align);
        out.push(Block::PageBreak);
        return;
    }

    // AlignElem задаёт горизонтальное выравнивание для вложенного контента.
    if let Some(a) = content.to_packed::<AlignElem>() {
        flush_pending(pending, out, align);
        let inner_align = align_from(a.alignment.get(StyleChain::default())).unwrap_or(align);
        let mut inner_pending = Vec::new();
        walk_into(&a.body, out, &mut inner_pending, inner_align);
        flush_pending(&mut inner_pending, out, inner_align);
        return;
    }

    // ── Блочные элементы: сбрасываем inline-буфер и эмитируем блок ──────

    if let Some(h) = content.to_packed::<HeadingElem>() {
        flush_pending(pending, out, align);
        let level = h.resolve_level(StyleChain::default()).get().min(6) as u8;
        let mut runs = runs_from_inline(&h.body);
        let heading_text = runs_plain_text(&runs);
        let label = content.label().map(|l| l.resolve().to_string());
        // `h.numbering.as_option()` различает три состояния поля:
        //   • `None`            — `numbering` локально не задан, действуют
        //                         либо `#set heading(numbering: ...)`, либо
        //                         наша эвристика по уровню/тексту;
        //   • `Some(None)`      — `#heading(numbering: none)` — автор явно
        //                         запретил нумерацию; уважаем безусловно;
        //   • `Some(Some(_))`   — задан конкретный шаблон/функция, считаем
        //                         заголовок нумерованным.
        // StyleChain::default() не несёт document-level set rules, поэтому
        // для случая `None` опираемся на эвристику service-heading.
        let numbered = match h.numbering.as_option() {
            Some(Some(_)) => true,
            Some(None) => false,
            None => (level == 1 && !is_service_heading(&heading_text)) || level == 2,
        };
        if level == 1 {
            // Разворачиваем cite-sentinel'ы (`zzCITEMARKzz … zzCITEENDzz`) ДО
            // uppercase: иначе токен станет `ZZCITEMARKZZ`, и поздний
            // expand_cite_sentinels (по lowercase-константе) его не найдёт —
            // в заголовок попадёт сырой sentinel вместо `[N]`. expand_runs
            // идемпотентна, поэтому повторный глобальный проход безопасен.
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

    // Одиночные ListItem/EnumItem/TermItem на уровне блока.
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

    // Формула: block-уровень → отдельный блок, inline → в буфер.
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
        // `#figure(kind: table, body)` остаётся таблицей, даже если body
        // обёрнут в `text(size: 8pt, ...)` / `align(...)` / `box(...)` для
        // landscape-форматирования. Без рекурсивного поиска такие таблицы
        // попадали в `Block::Figure` и получали подпись «Рисунок N.M».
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

    // Блок-схема: `#блок-схема(...)` из components.typ возвращает
    // `metadata((kind: "блок-схема", узлы: (...), связи: (...)))`. Walker
    // распознаёт словарь и эмитит нативный шейп-блок DrawingML вместо
    // PNG-растеризации. Прочие `metadata(...)` остаются невидимыми.
    if let Some(m) = content.to_packed::<MetadataElem>() {
        if let Some(spec) = flowchart_from_metadata_value(&m.value) {
            flush_pending(pending, out, align);
            out.push(Block::Flowchart(spec));
        }
        return;
    }

    // `#grid(...)` — это таблица для верстки (двухколоночная подпись на
    // титуле, plate-of-boxes на навигационной карте дашборда). В Word
    // выражаем через w:tbl, но без видимых границ и без заголовочной
    // строки — иначе разметка выглядит как сетка из ячеек.
    if let Some(g) = content.to_packed::<GridElem>() {
        flush_pending(pending, out, align);
        out.push(extract_grid(g));
        return;
    }

    // Оглавление. В Typst pre-layout `#outline(...)` — это `OutlineElem` с
    // полями `title` (Smart<Option<Content>>) и `depth` (Option<NonZeroUsize>).
    // Превращаем в `Block::Toc`, который билдер развернёт в Word-поле TOC.
    if let Some(o) = content.to_packed::<OutlineElem>() {
        flush_pending(pending, out, align);
        let title_runs = match o.title.get_cloned(StyleChain::default()) {
            typst::foundations::Smart::Custom(Some(c)) => runs_from_inline(&c),
            // `auto` → стандартный заголовок «Содержание»; `none` → без заголовка.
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
        let (source_path, extension) =
            image_source_info(&img.source.source, img.source.derived.data.as_slice());
        let raw_bytes = img.source.derived.data.to_vec();
        // SVG → PNG: см. svg_raster::svg_to_png. MS Word рендерит SVG
        // нестабильно, поэтому растеризуем до записи в word/media.
        // Python-компилятор делает то же через cairosvg.
        let (final_extension, final_bytes) = if extension == "svg" {
            match crate::svg_raster::svg_to_png(&raw_bytes) {
                Ok(png) => ("png".to_string(), png),
                Err(err) => {
                    log::warn!(
                        "SVG → PNG не удалась для {source_path}: {err:#}; \
                         оставляю исходный SVG (Word может не открыть)"
                    );
                    (extension, raw_bytes)
                }
            }
        } else {
            (extension, raw_bytes)
        };
        out.push(Block::Image {
            source_path,
            alt: img
                .alt
                .as_option()
                .as_ref()
                .and_then(|opt| opt.as_ref())
                .map(|e| e.to_string()),
            extension: final_extension,
            bytes: final_bytes,
        });
        return;
    }

    if content.is::<LineElem>() {
        flush_pending(pending, out, align);
        out.push(Block::HorizontalRule);
        return;
    }

    // Прозрачные контейнеры — рекурсируем в их тело.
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

    // `stack(...)` — вертикальная/горизонтальная компоновка нескольких
    // блоков. Без этой ветки `figure(stack(grid, grid, grid))` (типичный
    // приём для верстки flowchart-ов и многосекционных рисунков, см.
    // 2.1-Архитектура-и-модель-данных.typ) теряет все вложенные grid-ы
    // и таблицы — конвертер сваливался в inline-сбор и схлопывал контент.
    if let Some(stack) = content.to_packed::<StackElem>() {
        for child in &stack.children {
            if let StackChild::Block(body) = child {
                walk_into(body, out, pending, align);
            }
        }
        return;
    }

    // Hyperlink на уровне блока (редко). Если не блочный — упадёт в inline.
    if content.to_packed::<LinkElem>().is_some() {
        collect_inline(content, TextStyle::Normal, None, pending);
        return;
    }

    // ── Всё остальное считаем inline и копим в pending ──────────────────
    collect_inline(content, TextStyle::Normal, None, pending);
}

/// Если в буфере накопился непустой абзац, сбрасываем его как Block::Paragraph.
fn flush_pending(pending: &mut Vec<Run>, out: &mut Vec<Block>, align: Align) {
    if pending.is_empty() {
        return;
    }
    let mut runs = std::mem::take(pending);
    merge_text(&mut runs);
    trim_space_runs(&mut runs);
    if runs.is_empty() {
        return;
    }
    let only_space = runs.iter().all(|r| match r {
        Run::Text { text, .. } => text.chars().all(|c| c.is_whitespace()),
        _ => false,
    });
    if !only_space {
        out.push(Block::Paragraph { runs, align });
    }
}
