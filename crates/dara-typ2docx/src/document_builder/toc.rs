/// Word-поле TOC с уже подставленным результатом.
///
/// Структура:
/// ```text
/// <w:p>{ TOC \o "1-N" \h \z \u   ← одна-единственная инструкция, начало
/// <w:p>… запись 1 (hyperlink "ВВЕДЕНИЕ" + tab + PAGEREF vvedenie)
/// <w:p>… запись 2
/// …
/// <w:p>}                          ← конец TOC-поля
/// ```
///
/// Почему именно так, а не «пустое TOC-поле, Word сам заполнит при F9»:
/// если оставить тело TOC-поля пустым и пометить его `w:dirty="true"`,
/// Word при открытии показывает диалог «document contains fields that may
/// refer to other files» (TOC при `\u` может неявно ссылаться на другие
/// документы через `RD`-switch — Word перестраховывается). При полностью
/// заполненном TOC и без `w:dirty` диалог не возникает; пользователь сам
/// нажимает F9, чтобы пересчитать номера страниц.
///
/// Пустой `b.toc_entries` (например, в unit-тестах с одним `Block::Toc`) —
/// генерируем «короткое» TOC-поле без записей: оно валидно, но
/// функционально пусто; диалог тоже не возникнет, т.к. `dirty` не стоит.
fn write_toc(s: &mut String, title_runs: &[Run], depth: u8, b: &mut Builder) {
    if !title_runs.is_empty() {
        s.push_str("<w:p><w:pPr><w:pStyle w:val=\"TOCHeading\"/>");
        s.push_str("<w:ind w:firstLine=\"0\"/><w:jc w:val=\"center\"/>");
        s.push_str("</w:pPr>");
        write_runs(s, title_runs, b);
        s.push_str("</w:p>");
    }
    let depth = depth.clamp(1, 6);

    // Снимок TOC-записей с фильтром по глубине: иначе для `#outline(depth: 2)`
    // мы выдали бы и H3-заголовки, и поле TOC \o "1-2" перестало бы
    // совпадать с собственным телом (Word при F9 перерисует — расхождение
    // визуально мигнёт).
    let entries: Vec<TocEntry> = b
        .toc_entries
        .iter()
        .filter(|e| e.level <= depth)
        .cloned()
        .collect();

    // Открытие TOC-поля. Заголовок поля сидит в собственном <w:p>,
    // отдельно от записей — так делает Word при ручной вставке TOC.
    let _ = write!(
        s,
        "<w:p><w:pPr><w:pStyle w:val=\"TOC1\"/></w:pPr>\
         <w:r><w:fldChar w:fldCharType=\"begin\"/></w:r>\
         <w:r><w:instrText xml:space=\"preserve\"> TOC \\o \"1-{depth}\" \\h \\z \\u </w:instrText></w:r>\
         <w:r><w:fldChar w:fldCharType=\"separate\"/></w:r>\
         </w:p>"
    );

    // Сами записи: одна строка = заголовок-гиперссылка + лидер из точек
    // + PAGEREF.
    for entry in &entries {
        write_toc_entry(s, entry, b);
    }

    // Закрытие TOC-поля.
    s.push_str("<w:p><w:r><w:fldChar w:fldCharType=\"end\"/></w:r></w:p>");
}

/// Один абзац-запись TOC: «номер. Текст ........ N».
fn write_toc_entry(s: &mut String, entry: &TocEntry, b: &mut Builder) {
    let style = match entry.level {
        1 => "TOC1",
        2 => "TOC2",
        _ => "TOC3",
    };
    let _ = write!(s, "<w:p><w:pPr><w:pStyle w:val=\"{style}\"/>");
    s.push_str("<w:tabs><w:tab w:val=\"right\" w:leader=\"dot\" w:pos=\"9354\"/></w:tabs>");
    s.push_str("<w:ind w:firstLine=\"0\"/></w:pPr>");

    let bookmark = entry.bookmark.as_deref().map(|bm| b.bookmark_for(bm));

    // Текст записи = «<номер>. <текст>». Для главы 1 уровня дополнительно
    // капитализируем (дублирует поведение `outline.entry.where(level: 1)` в
    // miit-style): важно, чтобы строка в TOC выглядела так же, как сам
    // заголовок главы в тексте.
    let visible_text = format_toc_visible_text(entry);
    let bold = entry.level == 1;

    if let Some(bm) = bookmark.as_deref() {
        let _ = write!(
            s,
            "<w:hyperlink w:anchor=\"{}\" w:history=\"1\">",
            escape_xml_attr(bm)
        );
        write_toc_visible_run(s, &visible_text, bold);
        s.push_str("<w:r><w:tab/></w:r>");
        write_toc_pageref(s, bm, entry.page);
        s.push_str("</w:hyperlink>");
    } else {
        write_toc_visible_run(s, &visible_text, bold);
        s.push_str("<w:r><w:tab/></w:r>");
    }
    s.push_str("</w:p>");
}

fn format_toc_visible_text(entry: &TocEntry) -> String {
    // Для нумерованной главы 1 уровня — «ГЛАВА N. Заголовок» в верхнем
    // регистре.
    if entry.level == 1
        && !entry.number.is_empty()
        && entry.number.chars().all(|c| c.is_ascii_digit())
    {
        format!("ГЛАВА {}. {}", entry.number, entry.text.to_uppercase())
    } else if entry.level == 1 {
        entry.text.clone()
    } else if !entry.number.is_empty() {
        format!("{} {}", entry.number, entry.text)
    } else {
        entry.text.clone()
    }
}

fn write_toc_visible_run(s: &mut String, text: &str, bold: bool) {
    s.push_str("<w:r><w:rPr>");
    s.push_str("<w:rStyle w:val=\"Hyperlink\"/>");
    if bold {
        s.push_str("<w:b/>");
    }
    s.push_str("</w:rPr>");
    let _ = write!(
        s,
        "<w:t xml:space=\"preserve\">{}</w:t></w:r>",
        escape_xml_text(text)
    );
}

/// Эмит `PAGEREF`-поля с уже подставленным cached-значением номера
/// страницы. `page = Some(n)` → cached `n` — Word/просмотрщики покажут
/// корректный номер сразу при открытии файла, без F9 и без post-
/// processing через LibreOffice `update_fields()`. `None` → cached "1"
/// как fallback (Word при F9 поправит).
fn write_toc_pageref(s: &mut String, bookmark: &str, page: Option<u32>) {
    let page_text = page.map(|n| n.to_string()).unwrap_or_else(|| "1".to_string());
    let _ = write!(
        s,
        "<w:r><w:fldChar w:fldCharType=\"begin\"/></w:r>\
         <w:r><w:instrText xml:space=\"preserve\"> PAGEREF {} \\h </w:instrText></w:r>\
         <w:r><w:fldChar w:fldCharType=\"separate\"/></w:r>\
         <w:r><w:t>{}</w:t></w:r>\
         <w:r><w:fldChar w:fldCharType=\"end\"/></w:r>",
        escape_xml_attr(bookmark),
        escape_xml_text(&page_text)
    );
}

