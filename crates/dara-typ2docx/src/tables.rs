//! Доменная модель таблицы ВКР и (поэтапно) генератор DOCX-разметки.
//!
//! Сейчас в модуле: типы (`Table`, `ColSpec`, `Row`, `Cell`) и чистая
//! логика расчёта ширин столбцов (`resolve_widths`). Строка номеров
//! столбцов, авторазбивка длинных таблиц и генератор XML
//! `Table::to_docx_xml` добавляются следующими задачами.

use crate::ir::{Align, Run};

/// Полезная ширина текстового поля портретного листа, twips.
/// Лист A4 11906 минус левое поле 1701 и правое 567.
pub const PORTRAIT_USABLE: u32 = 9638;
/// То же для альбомной ориентации: лист 16838 минус те же поля.
pub const LANDSCAPE_USABLE: u32 = 14570;
/// Средняя ширина знака Times New Roman 9 пт в табличном стиле, twips.
const CHAR_TWIPS: u32 = 90;
/// Высота одной табличной строки при компактном одинарном интервале, twips.
const LINE_TWIPS: u32 = 240;
/// Бюджет высоты страницы под строки таблицы, twips (лист минус поля
/// и место под подпись).
const PAGE_BUDGET: u32 = 13000;
/// Потолок ширины Auto-столбца, twips — чтобы один столбец не занял
/// всю строку.
const AUTO_CAP: u32 = 5000;
/// Минимальная ширина столбца, twips.
const MIN_COL: u32 = 720;
/// Горизонтальный внутренний отступ ячейки для компактных таблиц, twips.
const TABLE_CELL_HORIZONTAL_MARGIN: u32 = 60;

/// Ширина столбца в терминах Typst `columns:`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ColSpec {
    /// Абсолютная ширина в twips (Typst `Rel`/`Abs`).
    Fixed(u32),
    /// Доля свободного места (Typst `Nfr`).
    Fraction(f32),
    /// По содержимому (Typst `auto`).
    Auto,
}

/// Есть ли у таблицы строка заголовка в исходной DSL-модели.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableHeader {
    Present,
    Absent,
}

impl TableHeader {
    pub fn is_present(self) -> bool {
        matches!(self, Self::Present)
    }
}

/// Политика отображения границ таблицы.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableBorders {
    Visible,
    Hidden,
}

impl TableBorders {
    fn ooxml_value(self) -> &'static str {
        match self {
            Self::Visible => "single",
            Self::Hidden => "nil",
        }
    }
}

/// Роль строки внутри таблицы.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableRowKind {
    Header,
    Body,
    Numbering,
}

/// Ячейка таблицы.
#[derive(Debug, Clone)]
pub struct Cell {
    pub runs: Vec<Run>,
    pub align: Align,
}

/// Строка таблицы.
#[derive(Debug, Clone)]
pub struct Row {
    pub cells: Vec<Cell>,
    /// Шапка и служебная строка номеров столбцов «1 2 3 …» отличаются
    /// от обычного тела.
    pub kind: TableRowKind,
}

/// Таблица ВКР целиком.
pub struct Table {
    /// Номер таблицы («3.2») — для подписи «Окончание табл. 3.2».
    pub number: String,
    /// Спецификации столбцов слева направо.
    pub columns: Vec<ColSpec>,
    /// Строки шапки (обычно одна).
    pub header: Vec<Row>,
    /// Строки тела.
    pub body: Vec<Row>,
    /// Рисовать ли видимые границы.
    pub borders: TableBorders,
}

/// Положение части длинной таблицы.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TablePartKind {
    First,
    Continuation,
}

/// Часть таблицы — то, что целиком помещается на одну страницу.
/// Вторая и далее части получают подпись «Окончание табл. X.Y» и
/// повторяют шапку.
#[derive(Debug, Clone)]
pub struct TablePart {
    pub rows: Vec<Row>,
    pub kind: TablePartKind,
}

include!("tables/model.rs");
include!("tables/widths.rs");
include!("tables/tests.rs");
