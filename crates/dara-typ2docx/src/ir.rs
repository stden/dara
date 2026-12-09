//! Внутреннее представление документа (IR).
//!
//! Парсер Typst приводит всё содержимое к этому набору блоков, а билдер
//! .docx читает только его. Такое разделение упрощает тестирование и
//! позволяет подменять backend (PDF/HTML/Markdown) без переписывания
//! логики обхода Content.

use crate::math_handler::MathNode;
use crate::tables::{ColSpec, TableBorders, TableHeader};

/// Документ = последовательность блоков верхнего уровня.
#[derive(Debug, Default, Clone)]
pub struct Document {
    pub blocks: Vec<Block>,
}

/// Горизонтальное выравнивание абзаца.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
    Both,
}

/// Тип списка в Typst/OOXML DSL.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ListKind {
    #[default]
    Unordered,
    Ordered,
}

impl ListKind {
    pub fn ooxml_num_id(self) -> u8 {
        match self {
            Self::Unordered => 1,
            Self::Ordered => 2,
        }
    }

    pub fn docx_style(self) -> &'static str {
        match self {
            Self::Unordered => "ListBullet",
            Self::Ordered => "ListNumber",
        }
    }
}

/// Один пункт списка может содержать вложенный список (UL/OL) или
/// просто текст. Поэтому `ListItem` — это дерево.
#[derive(Debug, Clone, Default)]
pub struct ListItem {
    pub runs: Vec<Run>,
    /// Вложенные подпункты (для иерархических списков). При выводе в OOXML
    /// уровень `ilvl` определяется глубиной рекурсии.
    pub children: Vec<ListItem>,
    /// Если задано — этот пункт сам открывает вложенный список другого типа
    /// (ordered ↔ unordered). Если None — наследует от родителя.
    pub child_list_kind: Option<ListKind>,
}

/// Колонка таблицы — текст + горизонтальное выравнивание.
#[derive(Debug, Clone)]
pub struct TableCell {
    pub runs: Vec<Run>,
    pub align: Align,
}

/// Источник в библиографии (`#bibitem("key", [body])`).
#[derive(Debug, Clone)]
pub struct BibEntry {
    pub key: String,
    pub runs: Vec<Run>,
}

/// Блоки верхнего уровня документа.
#[derive(Debug, Clone)]
pub enum Block {
    /// Заголовок уровня 1..6. `label` — Typst-метка `<...>` (используется
    /// для ссылок и нумерации).
    Heading {
        level: u8,
        runs: Vec<Run>,
        label: Option<String>,
        /// Если у заголовка явно отключена нумерация (`numbering: none`),
        /// мы не повышаем счётчик главы.
        numbered: bool,
    },
    /// Обычный абзац.
    Paragraph { runs: Vec<Run>, align: Align },
    /// Выключная (центрированная) формула. `label` — метка Typst.
    /// `number` — строковое представление номера для подстановки в скобки
    /// «(N.M)»; заполняется проходом нумерации даже если у формулы нет
    /// `label` — это позволяет автору ссылаться по `@eq_*`, а блок-формуле
    /// без метки получать номер в правом столбце.
    Equation {
        math: MathNode,
        label: Option<String>,
        number: Option<String>,
    },
    /// Маркированный или нумерованный список.
    List {
        kind: ListKind,
        items: Vec<ListItem>,
    },
    /// Таблица (прямоугольная). Первая строка считается шапкой при
    /// `TableHeader::Present`. `TableBorders::Hidden` — это таблица для
    /// вёрстки (Typst `#grid()` или `#table(stroke: none)`), у которой
    /// границы не рисуются. Влияет только на финальный OOXML, не на отбор данных.
    Table {
        header: TableHeader,
        borders: TableBorders,
        /// Спецификации ширин столбцов из Typst `columns:`.
        columns: Vec<ColSpec>,
        rows: Vec<Vec<TableCell>>,
        caption: Option<Vec<Run>>,
        label: Option<String>,
        /// Номер таблицы для подписи «Таблица N.M – …»; заполняется
        /// проходом нумерации, даже когда у таблицы нет `label` (например,
        /// одиночные таблицы в учебных образцах). `None` — таблица не
        /// учитывается в нумерации (нет ни caption, ни label).
        number: Option<String>,
    },
    /// Фигура — блок с подписью.
    Figure {
        caption: Option<Vec<Run>>,
        body: Vec<Block>,
        label: Option<String>,
        /// Номер рисунка для подписи «Рисунок N.M – …»; заполняется
        /// проходом нумерации даже без `label`.
        number: Option<String>,
    },
    /// Изображение: путь нужен для описания и SVG→PNG fallback, байты — для
    /// упаковки в `word/media/imageN.<ext>` при полноценном backend.
    Image {
        source_path: String,
        alt: Option<String>,
        extension: String,
        bytes: Vec<u8>,
    },
    /// Жёсткий разрыв страницы (`#pagebreak()`).
    PageBreak,
    /// Горизонтальная линия (`#line(length: 100%)`) — используется в
    /// титульном листе кафедрального шаблона.
    HorizontalRule,
    /// Запись библиографии.
    BibItem(BibEntry),
    /// Оглавление (Word-поле TOC). Глубина — сколько уровней включать
    /// (1..=6). Пустой `title_runs` означает «без заголовка» (как
    /// `#outline(title: none)`); если задано — выводится отдельным
    /// центрированным абзацем перед самим полем.
    Toc { title_runs: Vec<Run>, depth: u8 },
    /// Блок-схема: набор геометрических узлов и направленных связей,
    /// эмитируемых нативными DrawingML-шейпами в Word (без растеризации
    /// в PNG). Координаты узлов задаются автором явно — без авто-лайаута.
    /// Оборачивание `#figure(...)` снаружи добавит подпись «Рисунок N — …».
    Flowchart(FlowchartSpec),
}

/// Геометрия узла блок-схемы (преобразуется в `a:prstGeom prst="..."`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FlowchartShape {
    #[default]
    Rect,
    RoundRect,
    Rhombus,
    Ellipse,
    Parallelogram,
}

impl FlowchartShape {
    pub fn ooxml_prst(self) -> &'static str {
        match self {
            Self::Rect => "rect",
            Self::RoundRect => "roundRect",
            Self::Rhombus => "diamond",
            Self::Ellipse => "ellipse",
            Self::Parallelogram => "parallelogram",
        }
    }

    /// Названный конструктор по имени-алиасу (RU/EN, без учёта регистра).
    /// Намеренно не реализует `std::str::FromStr`, чтобы возвращать `None`,
    /// а не `Err`, для неизвестных алиасов — это удобнее на стороне walker'а,
    /// где «нераспознанная форма» означает «дефолт rect», а не «ошибка».
    pub fn parse_alias(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "rect" | "прямоугольник" | "действие" | "процесс" => {
                Some(Self::Rect)
            }
            "round" | "roundrect" | "стадион" | "терминатор-r" => {
                Some(Self::RoundRect)
            }
            "rhombus" | "diamond" | "ромб" | "решение" => Some(Self::Rhombus),
            "ellipse" | "oval" | "эллипс" | "овал" | "терминатор" => {
                Some(Self::Ellipse)
            }
            "parallelogram" | "параллелограмм" | "данные" | "ввод-вывод" => {
                Some(Self::Parallelogram)
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct FlowchartNode {
    pub id: String,
    pub label: String,
    pub shape: FlowchartShape,
    pub col: f64,
    pub row: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone)]
pub struct FlowchartEdge {
    pub from: String,
    pub to: String,
    pub label: Option<String>,
}

#[derive(Debug, Clone)]
pub struct FlowchartSpec {
    pub nodes: Vec<FlowchartNode>,
    pub edges: Vec<FlowchartEdge>,
    pub cell_w_cm: f64,
    pub cell_h_cm: f64,
}

/// Run — фрагмент абзаца с единым форматированием или специальным смыслом.
/// Начертание текстового run-а.
///
/// Enum, а не пара `(bold: bool, italic: bool)`: компилятор не путает
/// две соседних bool-переменных в шестиаргументных сигнатурах вида
/// `write_text_run(s, text, bold, italic, size, hyperlink_style)` —
/// до рефакторинга вызовы вида `write_text_run(..., italic, bold, ...)`
/// компилировались тихо. Правило `feedback_rust_enum_maximalism` в
/// памяти агента.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TextStyle {
    #[default]
    Normal,
    Bold,
    Italic,
    BoldItalic,
    Underline,
    BoldUnderline,
    ItalicUnderline,
    BoldItalicUnderline,
}

impl TextStyle {
    /// Восстановить enum из двух булевых флагов — для участков на
    /// границе с Typst-API (`StrongElem` + `EmphElem`).
    pub fn from_flags(bold: bool, italic: bool) -> Self {
        Self::from_flags_with_underline(bold, italic, false)
    }

    pub fn from_flags_with_underline(bold: bool, italic: bool, underline: bool) -> Self {
        match (bold, italic, underline) {
            (false, false, false) => Self::Normal,
            (true, false, false) => Self::Bold,
            (false, true, false) => Self::Italic,
            (true, true, false) => Self::BoldItalic,
            (false, false, true) => Self::Underline,
            (true, false, true) => Self::BoldUnderline,
            (false, true, true) => Self::ItalicUnderline,
            (true, true, true) => Self::BoldItalicUnderline,
        }
    }

    pub fn is_bold(self) -> bool {
        matches!(
            self,
            Self::Bold | Self::BoldItalic | Self::BoldUnderline | Self::BoldItalicUnderline
        )
    }

    pub fn is_italic(self) -> bool {
        matches!(
            self,
            Self::Italic | Self::BoldItalic | Self::ItalicUnderline | Self::BoldItalicUnderline
        )
    }

    pub fn is_underline(self) -> bool {
        matches!(
            self,
            Self::Underline
                | Self::BoldUnderline
                | Self::ItalicUnderline
                | Self::BoldItalicUnderline
        )
    }

    /// Добавить bold-флаг (для рекурсивного захода в `StrongElem`).
    pub fn with_bold(self) -> Self {
        Self::from_flags_with_underline(true, self.is_italic(), self.is_underline())
    }

    /// Добавить italic-флаг (для рекурсивного захода в `EmphElem`).
    pub fn with_italic(self) -> Self {
        Self::from_flags_with_underline(self.is_bold(), true, self.is_underline())
    }

    /// Добавить underline-флаг (для полей титульного листа).
    pub fn with_underline(self) -> Self {
        Self::from_flags_with_underline(self.is_bold(), self.is_italic(), true)
    }
}

#[derive(Debug, Clone)]
pub enum Run {
    Text {
        text: String,
        style: TextStyle,
        /// Кегль в половинках пункта (`<w:sz>`): `Some(60)` — 30 pt.
        /// `None` — кегль наследуется от стиля абзаца (тело — 14 pt).
        size: Option<u32>,
    },
    /// Текст с моноширинным форматированием (Typst `\`code\`` / `raw`).
    Code(String),
    /// Inline-формула внутри строки — эмитируется как `<m:oMath>` в том же
    /// абзаце.
    InlineMath(MathNode),
    /// Жёсткий перенос строки (Typst `\`).
    LineBreak,
    /// Гиперссылка — внешний URL с человекочитаемой подписью.
    Hyperlink { url: String, body: Vec<Run> },
    /// Ссылка на метку внутри документа (`@label`). Текст подбирается на
    /// этапе рендеринга через карту меток (см. `numbering`).
    Ref { target: String },
    /// Цитата на источник (`#cite(<key>)` / `@key`). Рендерится как `[N]`
    /// после прохода numbering, а до этого — placeholder.
    Cite { key: String },
    /// Группа цитат (одна `#src(<a>, <b>, <c>)` запись). Рендерится как
    /// `[N1, N2, N3]`, где каждое число — отдельная гиперссылка на свой
    /// bibitem. До прохода numbering — placeholder.
    CiteGroup { keys: Vec<String> },
}

impl Run {
    pub fn text(s: impl Into<String>) -> Self {
        Self::Text {
            text: s.into(),
            style: TextStyle::Normal,
            size: None,
        }
    }
    pub fn bold(s: impl Into<String>) -> Self {
        Self::Text {
            text: s.into(),
            style: TextStyle::Bold,
            size: None,
        }
    }
    pub fn italic(s: impl Into<String>) -> Self {
        Self::Text {
            text: s.into(),
            style: TextStyle::Italic,
            size: None,
        }
    }

    /// Гиперссылка с подписью, совпадающей с URL — типичный случай для
    /// auto-link'ов из библиографии. Подпись — один `Run::Text`.
    pub fn hyperlink_url(url: impl Into<String>) -> Self {
        let url = url.into();
        Self::Hyperlink {
            url: url.clone(),
            body: vec![Self::text(url)],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ir_enums_and_helpers_cover_all_variants() {
        assert_eq!(ListKind::Unordered.docx_style(), "ListBullet");
        assert_eq!(ListKind::Ordered.docx_style(), "ListNumber");
        assert_eq!(ListKind::Unordered.ooxml_num_id(), 1);
        assert_eq!(ListKind::Ordered.ooxml_num_id(), 2);

        assert_eq!(FlowchartShape::RoundRect.ooxml_prst(), "roundRect");
        assert_eq!(FlowchartShape::Rhombus.ooxml_prst(), "diamond");
        assert_eq!(FlowchartShape::Ellipse.ooxml_prst(), "ellipse");
        assert_eq!(FlowchartShape::Parallelogram.ooxml_prst(), "parallelogram");

        assert_eq!(
            FlowchartShape::parse_alias("roundrect"),
            Some(FlowchartShape::RoundRect)
        );
        assert_eq!(
            FlowchartShape::parse_alias("diamond"),
            Some(FlowchartShape::Rhombus)
        );
        assert_eq!(
            FlowchartShape::parse_alias("ellipse"),
            Some(FlowchartShape::Ellipse)
        );
        assert_eq!(
            FlowchartShape::parse_alias("parallelogram"),
            Some(FlowchartShape::Parallelogram)
        );
        assert_eq!(FlowchartShape::parse_alias("unknown"), None);

        let all = TextStyle::Normal.with_bold().with_italic().with_underline();
        assert_eq!(all, TextStyle::BoldItalicUnderline);
        assert!(all.is_bold() && all.is_italic() && all.is_underline());
        assert_eq!(TextStyle::from_flags(false, false), TextStyle::Normal);
        assert_eq!(TextStyle::from_flags(true, true), TextStyle::BoldItalic);
        assert_eq!(
            TextStyle::from_flags_with_underline(false, false, true),
            TextStyle::Underline
        );
        assert_eq!(
            TextStyle::from_flags_with_underline(true, false, true),
            TextStyle::BoldUnderline
        );
        assert_eq!(
            TextStyle::from_flags_with_underline(false, true, true),
            TextStyle::ItalicUnderline
        );

        let link = Run::hyperlink_url("https://example.com");
        assert!(matches!(link, Run::Hyperlink { url, .. } if url == "https://example.com"));
    }
}
