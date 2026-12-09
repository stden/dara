// ─────────────────────────────────────────────────────────────────────────────
// document_builder/headings.rs — эмиссия абзацных конструкций OOXML.
//
// Ответственность файла
// ---------------------
// Файл собирает один уровень — «абзац» в терминах Word: w:p с pPr и
// набором runs. Конкретно:
//   * `write_heading`        — заголовки h1..h6 (стиль Heading{N}, нумерация
//                              «ГЛАВА N.» / «N.M.», bookmark для @ref);
//   * `write_paragraph`      — обычный текст (Normal/Bibitem), управление
//                              first-line indent и line spacing;
//   * `write_equation`       — выключная формула с опциональным номером
//                              «(N.M)» справа;
//   * `write_list_at`        — рекурсивный обход маркированных/нумерованных
//                              списков с уровнем `ilvl`;
//   * `write_caption`        — подписи «Рисунок …» / «Таблица …» по 5-07.
//
// Ключевые архитектурные решения
// -----------------------------
// 1. **Прямой вывод XML строкой.** Никакого DOM/AST для OOXML — мы пишем
//    в `&mut String`. Это даёт нам полный контроль над порядком атрибутов
//    и whitespace (важно для пост-проверки .NET-валидатором и для
//    стабильных диффов docx-strict-eq), и убирает целый класс
//    проблем «крейт собрал валидный, но не совпадающий с эталоном XML».
// 2. **Порядок дочерних элементов pPr фиксирован схемой `CT_PPrBase`.**
//    OOXML-схема описывает строгий sequence: pStyle → keepNext → spacing →
//    ind → … → jc → … . Перепутали порядок — `OpenXmlValidator` падает с
//    `Sch_UnexpectedElementContentExpectingComplex`. См. комментарий в
//    `write_caption`.
// 3. **Формула с номером — двухколоночная таблица без видимых границ.**
//    Альтернатива — табстопы (`<w:tabs>` + `<w:tab/>`-разделитель). Tabs
//    в Word ломаются, если строка формулы переносится, потому что OMML —
//    inline-объект, а tab-stop живёт в свойствах абзаца. Таблица решает
//    задачу однозначно: левая ячейка центрирует формулу, правая прижимает
//    «(N.M)» к правому краю, `cantSplit` не даёт разорвать пару между
//    страницами. Ширина правой ячейки — фиксированная (`NUMBER_WIDTH_TWIPS`).
// 4. **Шаблон таблицы — константа со «placeholder»-ами `{0}/{1}/{2}`,
//    подменяемыми через `replace`.** Это «формат-без-format!()», потому что
//    шаблон содержит фигурные скобки внутри XML-атрибутов; `format!` пришлось
//    бы экранировать `{{`/`}}` десятки раз. Менее идиоматично, чем
//    `write!`, но читается легко.
// 5. **Нумерация в счётчиках Builder, а не в IR.** `current_chapter` и
//    `current_section` живут в `Builder`, потому что глобальное состояние
//    рендера естественно течёт через единственный экземпляр; класть это в
//    IR пришлось бы из-за прохода `numbering::assign_numbers`, но он
//    уже наполняет `number: Some(...)` для рисунков/таблиц/формул, а
//    префиксы заголовков считаются на месте эмиссии (исторически — чтобы
//    отлавливать `numbered=false` через service-эвристику без второго
//    прохода).
// 6. **Приложения выравниваются по правому краю** (`is_appendix_marker`):
//    5-07 предписывает «Приложение А» справа, далее с новой строки —
//    название по центру; эта проверка нужна только для первого абзаца
//    приложения и опирается на текст («начинается с „Приложение “ и без
//    тире» — тире появилось бы при числовой нумерации, а буква одна).
// ─────────────────────────────────────────────────────────────────────────────

fn write_heading(
    s: &mut String,
    level: u8,
    runs: &[Run],
    label: Option<&str>,
    numbered: bool,
    b: &mut Builder,
) {
    let style = format!("Heading{}", level.clamp(1, 6));
    s.push_str("<w:p><w:pPr>");
    let _ = write!(s, "<w:pStyle w:val=\"{style}\"/>");
    if level == 1 {
        s.push_str("<w:pageBreakBefore/>");
    }
    let outline = level.saturating_sub(1).min(5);
    let heading_align = if is_appendix_marker(runs) {
        "right"
    } else {
        "center"
    };
    let _ = write!(
        s,
        "<w:spacing w:before=\"240\" w:after=\"240\" w:line=\"360\" w:lineRule=\"auto\"/>\
         <w:ind w:firstLine=\"0\"/>\
         <w:jc w:val=\"{heading_align}\"/>\
         <w:outlineLvl w:val=\"{outline}\"/>"
    );
    s.push_str("</w:pPr>");

    let mut bookmark_id = None;
    if let Some(lbl) = label {
        let id = b.next_bookmark();
        bookmark_id = Some(id);
        let name = b.bookmark_for(lbl);
        write_bookmark_start(s, &name, id);
    }

    if numbered {
        let prefix = match level {
            1 => {
                b.current_chapter += 1;
                b.current_section = 0;
                Some(format!("ГЛАВА {}. ", b.current_chapter))
            }
            2 => {
                // Зеркалит numbering::assign_numbers (numbering.rs): счётчик
                // параграфа шагает для ЛЮБОГО нумерованного заголовка уровня 2,
                // и префикс — «{глава}.{параграф}.» даже при current_chapter==0.
                // Иначе тело документа («без номера») и TOC/@ref («0.N»)
                // разойдутся. В реальной ВКР § всегда внутри главы, поэтому в
                // обычном пути поведение не меняется.
                b.current_section += 1;
                Some(format!("{}.{}. ", b.current_chapter, b.current_section))
            }
            _ => None,
        };
        if let Some(prefix) = prefix {
            let _ = write!(
                s,
                "<w:r><w:rPr><w:b/><w:bCs/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r>",
                escape_xml_text(&prefix)
            );
        }
    } else if level == 1 {
        b.current_section = 0;
    }

    write_heading_runs(s, runs, b);

    if let Some(id) = bookmark_id {
        write_bookmark_end(s, id);
    }

    s.push_str("</w:p>");
}

fn write_paragraph(
    s: &mut String,
    runs: &[Run],
    style: Option<&str>,
    align: Align,
    b: &mut Builder,
) {
    let is_code_listing = !runs.is_empty() && runs.iter().all(|run| matches!(run, Run::Code(_)));
    let effective_align = if is_code_listing { Align::Left } else { align };
    s.push_str("<w:p><w:pPr>");
    let name = style.unwrap_or("Normal");
    let _ = write!(s, "<w:pStyle w:val=\"{name}\"/>");
    if name == "Normal" {
        let first_line = if b.on_title_page {
            "0"
        } else if effective_align == Align::Both {
            "709"
        } else {
            "0"
        };
        let line = if b.on_title_page { "240" } else { "360" };
        let _ = write!(
            s,
            "<w:spacing w:before=\"0\" w:after=\"0\" w:line=\"{line}\" w:lineRule=\"auto\"/>\
             <w:ind w:firstLine=\"{first_line}\"/>"
        );
    }
    if name == "Bibitem" {
        s.push_str(
            "<w:spacing w:before=\"60\" w:after=\"60\"/>\
             <w:ind w:left=\"567\" w:hanging=\"567\" w:firstLine=\"0\"/>\
             <w:jc w:val=\"both\"/>",
        );
    }
    write_alignment(s, effective_align);
    s.push_str("</w:pPr>");
    write_runs(s, runs, b);
    s.push_str("</w:p>");
}

fn write_alignment(s: &mut String, align: Align) {
    match align {
        Align::Both => s.push_str("<w:jc w:val=\"both\"/>"),
        Align::Left => s.push_str("<w:jc w:val=\"left\"/>"),
        Align::Center => s.push_str("<w:jc w:val=\"center\"/>"),
        Align::Right => s.push_str("<w:jc w:val=\"right\"/>"),
    }
}

fn is_appendix_marker(runs: &[Run]) -> bool {
    let text = runs_plain_text(runs);
    let trimmed = text.trim();
    trimmed.starts_with("Приложение ") && !trimmed.contains('—')
}

fn runs_plain_text(runs: &[Run]) -> String {
    let mut out = String::new();
    for run in runs {
        match run {
            Run::Text { text, .. } | Run::Code(text) => out.push_str(text),
            Run::LineBreak => out.push(' '),
            Run::Hyperlink { body, .. } => out.push_str(&runs_plain_text(body)),
            _ => {}
        }
    }
    out
}

/// Общие свойства абзаца для формул и колонок таблицы формул:
/// одинарные spacing'и + сброс отступа красной строки. Выравнивание —
/// отдельный enum-аргумент.
const EQUATION_PARA_PROPS: &str =
    "<w:spacing w:before=\"120\" w:after=\"120\" w:line=\"360\" w:lineRule=\"auto\"/>\
     <w:ind w:firstLine=\"0\"/>";

/// Формула без номера — всегда центрированный абзац. Нумерованный
/// вариант строится отдельно через табуляторы (см. `write_equation`),
/// поэтому отдельного выравнивания «вправо» здесь не требуется.
fn open_equation_paragraph(s: &mut String, style: &str) {
    let _ = write!(
        s,
        "<w:p><w:pPr><w:pStyle w:val=\"{style}\"/>{EQUATION_PARA_PROPS}<w:jc w:val=\"center\"/></w:pPr>"
    );
}

fn write_equation_math(s: &mut String, math: &crate::math_handler::MathNode) {
    // Единственный слой — видимый редактируемый OMML. Прежний дублирующий
    // текстовый слой убран: `<w:vanish/>` не скрывает Office Math, поэтому
    // формула печаталась дважды (плоский текст + сама формула).
    s.push_str(&math.to_omml_inline());
}

/// Оборачивает запись `inner` в bookmarkStart/End, если задан label.
/// Без label — просто вызывает inner. Унифицирует ветви, которые раньше
/// дублировали bookmark-логику вокруг OMML.
fn with_optional_bookmark(
    s: &mut String,
    label: Option<&str>,
    b: &mut Builder,
    inner: impl FnOnce(&mut String),
) {
    let Some(lbl) = label else {
        inner(s);
        return;
    };
    let id = b.next_bookmark();
    let name = b.bookmark_for(lbl);
    write_bookmark_start(s, &name, id);
    inner(s);
    write_bookmark_end(s, id);
}

fn write_equation(
    s: &mut String,
    math: &crate::math_handler::MathNode,
    label: Option<&str>,
    number: Option<String>,
    b: &mut Builder,
) {
    let num_text = match number {
        Some(n) => format!("({n})"),
        None => label.map(|l| format!("({l})")).unwrap_or_default(),
    };

    // Случай 1: формула без номера — просто центрированный абзац.
    if num_text.is_empty() {
        open_equation_paragraph(s, "Equation");
        with_optional_bookmark(s, label, b, |s| write_equation_math(s, math));
        s.push_str("</w:p>");
        return;
    }

    // Случай 2: формула + номер «(N.M)» — ОДИН абзац с двумя табуляторами,
    // как в принятом эталоне ВКР: центр-таб выносит формулу на середину
    // строки, правый таб прижимает номер к правому полю. Это нативная
    // типографика Word (jc=left + tabs), без таблицы-обёртки: прежняя
    // эмиссия безрамочным `<w:tbl>` плодила десятки лишних «таблиц»,
    // расходящихся с эталоном (107 против 30).
    const CENTER_TAB_TWIPS: u32 = TEXT_WIDTH_TWIPS / 2;
    let _ = write!(
        s,
        "<w:p><w:pPr><w:pStyle w:val=\"Equation\"/>\
         <w:tabs><w:tab w:val=\"center\" w:pos=\"{CENTER_TAB_TWIPS}\"/>\
         <w:tab w:val=\"right\" w:pos=\"{TEXT_WIDTH_TWIPS}\"/></w:tabs>\
         <w:spacing w:before=\"0\" w:after=\"0\" w:line=\"360\" w:lineRule=\"auto\"/>\
         <w:ind w:firstLine=\"0\"/><w:jc w:val=\"left\"/></w:pPr>\
         <w:r><w:tab/></w:r>"
    );
    with_optional_bookmark(s, label, b, |s| write_equation_math(s, math));
    let _ = write!(
        s,
        "<w:r><w:tab/></w:r><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
        escape_xml_text(&num_text)
    );
}

fn write_list_at(s: &mut String, kind: ListKind, items: &[ListItem], ilvl: u32, b: &mut Builder) {
    let num_id = kind.ooxml_num_id();
    let lvl = ilvl.min(2);
    for item in items {
        s.push_str("<w:p><w:pPr>");
        let _ = write!(
            s,
            "<w:pStyle w:val=\"ListParagraph\"/>\
             <w:numPr><w:ilvl w:val=\"{lvl}\"/><w:numId w:val=\"{num_id}\"/></w:numPr>\
             <w:spacing w:before=\"0\" w:after=\"0\" w:line=\"360\" w:lineRule=\"auto\"/>\
             <w:ind w:firstLine=\"709\"/>\
             <w:jc w:val=\"both\"/>"
        );
        s.push_str("</w:pPr>");
        write_runs(s, &item.runs, b);
        s.push_str("</w:p>");
        if !item.children.is_empty() {
            let child_kind = item.child_list_kind.unwrap_or(kind);
            write_list_at(s, child_kind, &item.children, ilvl + 1, b);
        }
    }
}

fn write_caption(s: &mut String, prefix: &str, runs: &[Run], label: Option<&str>, b: &mut Builder) {
    // Порядок child-элементов pPr фиксирован схемой OOXML (CT_PPrBase):
    // pStyle → keepNext → ... → spacing → ind → ... → jc. keepNext в конце —
    // Sch_UnexpectedElementContentExpectingComplex в .NET-валидаторе.
    s.push_str("<w:p><w:pPr><w:pStyle w:val=\"Caption\"/><w:keepNext/>");
    if prefix.starts_with("Таблица") {
        s.push_str(
            "<w:spacing w:before=\"120\" w:after=\"240\"/>\
             <w:ind w:firstLine=\"709\"/>\
             <w:jc w:val=\"both\"/>",
        );
    } else {
        s.push_str(
            "<w:spacing w:before=\"120\" w:after=\"240\"/>\
             <w:ind w:firstLine=\"0\"/>\
             <w:jc w:val=\"center\"/>",
        );
    }
    s.push_str("</w:pPr>");

    let mut bookmark_id = None;
    if let Some(lbl) = label {
        let id = b.next_bookmark();
        bookmark_id = Some(id);
        let name = b.bookmark_for(lbl);
        write_bookmark_start(s, &name, id);
    }

    let _ = write!(
        s,
        "<w:r><w:t xml:space=\"preserve\">{} – </w:t></w:r>",
        escape_xml_text(prefix)
    );
    write_runs(s, runs, b);

    if let Some(id) = bookmark_id {
        write_bookmark_end(s, id);
    }

    s.push_str("</w:p>");
}
