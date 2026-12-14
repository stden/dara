//! Domain model for structured tables, column-width resolution, and OOXML table emission.

use crate::ir::{Align, Run};

/// Usable text width on portrait A4 in twips (`11906 - 1701 left - 567 right`).
pub const PORTRAIT_USABLE: u32 = 9638;
/// Usable text width on landscape A4 in twips (`16838 - 1701 - 567`).
pub const LANDSCAPE_USABLE: u32 = 14570;
/// Average character width in twips for 9 pt Times New Roman table text.
const CHAR_TWIPS: u32 = 90;
/// Single-spaced compact table row height in twips.
const LINE_TWIPS: u32 = 240;
/// Vertical page height budget allocated to table body/header rows in twips.
const PAGE_BUDGET: u32 = 13000;
/// Upper bound on an `Auto` column width in twips so one column cannot starve others.
const AUTO_CAP: u32 = 5000;
/// Minimum column width in twips.
const MIN_COL: u32 = 720;
/// Left/right horizontal cell margin for compact tables in twips.
const TABLE_CELL_HORIZONTAL_MARGIN: u32 = 60;

/// Column width constraint from Typst `columns:`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ColSpec {
    /// Fixed width in twips (Typst `Rel`/`Abs`).
    Fixed(u32),
    /// Fractional share of remaining space (Typst `Nfr`).
    Fraction(f32),
    /// Content-based automatic width (Typst `auto`).
    Auto,
}

/// Whether the source table defines a header row.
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

/// Table border visibility policy.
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

/// Role of a row inside a table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableRowKind {
    Header,
    Body,
    Numbering,
}

/// Table cell.
#[derive(Debug, Clone)]
pub struct Cell {
    pub runs: Vec<Run>,
    pub align: Align,
}

/// Table row.
#[derive(Debug, Clone)]
pub struct Row {
    pub cells: Vec<Cell>,
    /// Distinguishes header and column-numbering (`1 2 3 ...`) rows from body rows.
    pub kind: TableRowKind,
}

/// High-level table model supporting multi-page splitting and landscape detection.
pub struct Table {
    /// Table number (e.g. `"3.2"`) used on continuation labels.
    pub number: String,
    /// Left-to-right column specifications.
    pub columns: Vec<ColSpec>,
    /// Header rows (typically one).
    pub header: Vec<Row>,
    /// Body rows.
    pub body: Vec<Row>,
    /// Border visibility policy.
    pub borders: TableBorders,
}

/// Position of a page-split table fragment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TablePartKind {
    First,
    Continuation,
}

/// Single page-sized table chunk; continuation parts repeat headers and carry continuation labels.
#[derive(Debug, Clone)]
pub struct TablePart {
    pub rows: Vec<Row>,
    pub kind: TablePartKind,
}

include!("tables/model.rs");
include!("tables/widths.rs");
include!("tables/tests.rs");
