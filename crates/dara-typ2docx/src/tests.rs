use super::sanitize_bibitem_body;

#[test]
fn sanitize_bibitem_body_preserves_https_urls() {
    let body = "Источник. – URL: https://example.com/path (дата обращения: 17.04.2026).";

    assert_eq!(
        sanitize_bibitem_body(body),
        "Источник. – URL: https://example.com/path (дата обращения: 17.04.2026)."
    );
}

#[test]
fn sanitize_bibitem_body_removes_typst_line_comments() {
    let body = "Источник. // служебный комментарий\nПродолжение.";

    assert_eq!(sanitize_bibitem_body(body), "Источник. Продолжение.");
}

#[test]
fn sanitize_bibitem_body_keeps_escaped_underscore_in_url() {
    // `\_` — экранированное подчёркивание Typst: должно стать литералом `_`,
    // а не сниматься как разметка курсива (URL services_news, не servicesnews).
    let body = "Режим доступа: https://example.com/docs/services\\_news/2015/0302.";

    assert_eq!(
        sanitize_bibitem_body(body),
        "Режим доступа: https://example.com/docs/services_news/2015/0302."
    );
}

#[test]
fn sanitize_bibitem_body_preserves_journal_separator() {
    let body = "Статья [Текст] / А. А. Автор // Журнал. – 2024. – № 1. – С. 1–5.";

    assert_eq!(
        sanitize_bibitem_body(body),
        "Статья [Текст] / А. А. Автор // Журнал. – 2024. – № 1. – С. 1–5."
    );
}
