//! Intermediate Representation (IR) of a document.
//!
//! The Typst walker normalizes all content into these blocks, and `.docx`
//! builders read only this IR so emitters stay isolated from Typst internals.

use crate::math_handler::MathNode;
use crate::tables::{ColSpec, TableBorders, TableHeader};

/// Document: ordered sequence of top-level blocks.
#[derive(Debug, Default, Clone)]
pub struct Document {
    pub blocks: Vec<Block>,
}

/// Horizontal paragraph alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
    Both,
}

/// List kind in the Typst/OOXML model.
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

/// One list item may contain a nested UL/OL list or plain runs, forming a tree.
#[derive(Debug, Clone, Default)]
pub struct ListItem {
    pub runs: Vec<Run>,
    /// Nested sub-items for hierarchical lists (`ilvl` comes from recursion depth in OOXML).
    pub children: Vec<ListItem>,
    /// Explicit list kind when this item opens a sub-list of a different type;
    /// `None` inherits the parent list kind.
    pub child_list_kind: Option<ListKind>,
}

/// Table cell containing inline runs and horizontal alignment.
#[derive(Debug, Clone)]
pub struct TableCell {
    pub runs: Vec<Run>,
    pub align: Align,
}

/// Bibliography source entry (`#bibitem("key", [body])`).
#[derive(Debug, Clone)]
pub struct BibEntry {
    pub key: String,
    pub runs: Vec<Run>,
}

/// Top-level document block.
#[derive(Debug, Clone)]
pub enum Block {
    /// Heading of level `1..=6`. `label` is a Typst `<...>` label for cross-references and numbering.
    Heading {
        level: u8,
        runs: Vec<Run>,
        label: Option<String>,
        /// When `false` (`numbering: none`), the chapter counter is not incremented.
        numbered: bool,
    },
    /// Standard text paragraph.
    Paragraph { runs: Vec<Run>, align: Align },
    /// Centered display equation with optional Typst `label` and `(N.M)` `number`.
    /// `number` is populated by the numbering pass even without a `label` so unlabeled
    /// equations still receive right-aligned numbers in the equation table.
    Equation {
        math: MathNode,
        label: Option<String>,
        number: Option<String>,
    },
    /// Bulleted or numbered list.
    List {
        kind: ListKind,
        items: Vec<ListItem>,
    },
    /// Rectangular table. Row 0 is treated as a header when `header == TableHeader::Present`.
    /// `TableBorders::Hidden` represents borderless layout tables (`#grid()` or
    /// `#table(stroke: none)`) and affects only OOXML styling.
    Table {
        header: TableHeader,
        borders: TableBorders,
        /// Column width specifications from Typst `columns:`.
        columns: Vec<ColSpec>,
        rows: Vec<Vec<TableCell>>,
        caption: Option<Vec<Run>>,
        label: Option<String>,
        /// Formatted table number filled by the numbering pass even when unlabeled;
        /// `None` excludes captionless, unlabeled tables from numbering.
        number: Option<String>,
    },
    /// Captioned figure block.
    Figure {
        caption: Option<Vec<Run>>,
        body: Vec<Block>,
        label: Option<String>,
        /// Formatted figure number filled by the numbering pass even when unlabeled.
        number: Option<String>,
    },
    /// Embedded image: `source_path` identifies the asset (and SVG->PNG fallback),
    /// while `bytes` are packed into `word/media/imageN.<ext>`.
    Image {
        source_path: String,
        alt: Option<String>,
        extension: String,
        bytes: Vec<u8>,
    },
    /// Explicit page break (`#pagebreak()`).
    PageBreak,
    /// Horizontal rule (`#line(length: 100%)`), e.g. on title-page signature lines.
    HorizontalRule,
    /// Bibliography item.
    BibItem(BibEntry),
    /// Table of Contents (Word TOC field) with depth `1..=6`. Empty `title_runs`
    /// means no heading (`#outline(title: none)`); non-empty renders centered above the field.
    Toc { title_runs: Vec<Run>, depth: u8 },
    /// Flowchart encoded as DrawingML shapes with explicit author coordinates
    /// (wrapped in `#figure(...)` for figure captioning).
    Flowchart(FlowchartSpec),
}

/// Geometry preset of a flowchart node (`a:prstGeom prst="..."`).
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

    /// Named alias constructor (RU/EN, case-insensitive). Intentionally returns
    /// `Option` instead of implementing `FromStr` so unknown shape aliases cleanly
    /// default to `Rect` in the walker rather than failing compilation.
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

/// Style flags for a text [`Run`].
///
/// Using an enum instead of `(bold: bool, italic: bool)` prevents callers from
/// accidentally swapping adjacent booleans at multi-argument call sites.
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
    /// Construct from Typst bold/italic flags (`StrongElem` / `EmphElem`).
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

    /// Enable bold styling (when entering `StrongElem`).
    pub fn with_bold(self) -> Self {
        Self::from_flags_with_underline(true, self.is_italic(), self.is_underline())
    }

    /// Enable italic styling (when entering `EmphElem`).
    pub fn with_italic(self) -> Self {
        Self::from_flags_with_underline(self.is_bold(), true, self.is_underline())
    }

    /// Enable underline styling (used for title-page form lines).
    pub fn with_underline(self) -> Self {
        Self::from_flags_with_underline(self.is_bold(), self.is_italic(), true)
    }
}

#[derive(Debug, Clone)]
pub enum Run {
    Text {
        text: String,
        style: TextStyle,
        /// Font size in half-points (`<w:sz>`): e.g. `Some(60)` means 30 pt.
        /// `None` inherits the paragraph style font size (14 pt body).
        size: Option<u32>,
    },
    /// Monospace inline code (`\`code\`` / `raw`).
    Code(String),
    /// Inline math emitted as `<m:oMath>` within the paragraph.
    InlineMath(MathNode),
    /// Hard line break (Typst `\`).
    LineBreak,
    /// Hyperlink to an external URL with formatted child runs.
    Hyperlink { url: String, body: Vec<Run> },
    /// Internal cross-reference (`@label`), resolved via the `numbering` label map.
    Ref { target: String },
    /// Bibliography citation (`#cite(<key>)` / `@key`), rendered as `[N]` after numbering.
    Cite { key: String },
    /// Grouped citations (e.g. `#src(<a>, <b>)`), rendered as `[N1, N2]` with per-item links.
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

    /// Hyperlink whose anchor label equals the target URL (common for bibliography URLs).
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
