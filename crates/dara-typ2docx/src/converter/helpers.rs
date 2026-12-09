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
    out.trim().to_string()
}

/// Служебный заголовок ВКР по МУ 5-07: фиксированный набор из шести
/// разделов. Enum (а не пары «строка ↔ slug» в двух местах) даёт
/// exhaustive match: добавление нового служебного заголовка требует
/// расширения этого типа, и компилятор подсказывает все сайты,
/// где он используется (bookmark в TOC, эвристика «нумеровать ли»).
///
/// До рефакторинга список из шести значений дублировался в двух
/// функциях (`is_service_heading` и `service_heading_slug`), и опечатка
/// «ВЕДЕНИЕ» в одной не ловилась другой.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum ServiceHeadingKind {
    Contents,
    Definitions,
    Vvedenie,
    Zaklyuchenie,
    Sources,
    Prilozhenie,
}

impl ServiceHeadingKind {
    fn from_text(text: &str) -> Option<Self> {
        match text.trim().to_uppercase().as_str() {
            "СОДЕРЖАНИЕ" => Some(Self::Contents),
            "ОПРЕДЕЛЕНИЯ, ОБОЗНАЧЕНИЯ И СОКРАЩЕНИЯ" => Some(Self::Definitions),
            "ВВЕДЕНИЕ" => Some(Self::Vvedenie),
            "ЗАКЛЮЧЕНИЕ" => Some(Self::Zaklyuchenie),
            "СПИСОК ИСПОЛЬЗУЕМЫХ ИСТОЧНИКОВ" => Some(Self::Sources),
            "ПРИЛОЖЕНИЯ" => Some(Self::Prilozhenie),
            _ => None,
        }
    }

    /// Латинский bookmark-id для TOC-ссылки. `None` для СОДЕРЖАНИЕ:
    /// само оглавление не может ссылаться на самого себя в TOC-поле.
    fn bookmark_slug(self) -> Option<&'static str> {
        match self {
            Self::Contents => None,
            Self::Definitions => Some("definitions"),
            Self::Vvedenie => Some("vvedenie"),
            Self::Zaklyuchenie => Some("zaklyuchenie"),
            Self::Sources => Some("sources"),
            Self::Prilozhenie => Some("prilozhenie"),
        }
    }
}

fn is_service_heading(text: &str) -> bool {
    ServiceHeadingKind::from_text(text).is_some()
}

fn uppercase_text_runs(runs: &mut [Run]) {
    for run in runs {
        match run {
            Run::Text { text, .. } | Run::Code(text) => *text = text.to_uppercase(),
            Run::Hyperlink { body, .. } => uppercase_text_runs(body),
            _ => {}
        }
    }
}

fn trim_space_runs(runs: &mut Vec<Run>) {
    while matches!(runs.first(), Some(Run::Text { text, .. }) if text.trim().is_empty()) {
        runs.remove(0);
    }
    while matches!(runs.last(), Some(Run::Text { text, .. }) if text.trim().is_empty()) {
        runs.pop();
    }
}

fn trim_run_text_edges(runs: &mut Vec<Run>) {
    trim_space_runs(runs);
    if let Some(Run::Text { text, .. }) = runs.first_mut() {
        *text = text.trim_start().to_string();
    }
    if let Some(Run::Text { text, .. }) = runs.last_mut() {
        *text = text.trim_end().to_string();
    }
    trim_space_runs(runs);
}

fn align_from(alignment: Alignment) -> Option<Align> {
    use HAlignment::*;
    let h = match alignment {
        Alignment::H(h) => Some(h),
        Alignment::Both(h, _) => Some(h),
        _ => None,
    }?;
    Some(match h {
        Left | Start => Align::Left,
        Right | End => Align::Right,
        Center => Align::Center,
    })
}

fn image_source_info(source: &DataSource, bytes: &[u8]) -> (String, String) {
    match source {
        DataSource::Path(path) => {
            let source_path = path.to_string();
            let extension = std::path::Path::new(source_path.as_str())
                .extension()
                .and_then(|e| e.to_str())
                .map(normalize_image_extension)
                .unwrap_or_else(|| infer_image_extension(bytes).to_string());
            (source_path, extension)
        }
        DataSource::Bytes(_) => (
            "embedded-image".to_string(),
            infer_image_extension(bytes).to_string(),
        ),
    }
}

fn normalize_image_extension(ext: &str) -> String {
    match ext.to_ascii_lowercase().as_str() {
        "jpeg" => "jpg".to_string(),
        "svgz" => "svg".to_string(),
        other => other.to_string(),
    }
}

fn infer_image_extension(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        "jpg"
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        "gif"
    } else if bytes.iter().copied().find(|b| !b.is_ascii_whitespace()) == Some(b'<') {
        "svg"
    } else {
        "bin"
    }
}

// ─── Inline (runs) ───────────────────────────────────────────────────────

