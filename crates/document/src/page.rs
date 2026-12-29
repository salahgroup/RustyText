use crate::{Block, Border, NumberFormat, Paragraph};
use rt_core::{Color, Insets, Length, NodeId, Size};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Section {
    pub id: NodeId,
    pub start: SectionStart,
    pub page: PageSetup,
    pub blocks: Vec<Arc<Block>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum SectionStart {
    NewPage,
    EvenPage,
    OddPage,
    NewColumn,
    /** Same page: only the columns change. */
    Continuous,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Orientation {
    Portrait,
    Landscape,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct PageSetup {
    /// As laid out: wider than high in landscape.
    pub size: Size,
    pub margins: Insets,
    pub gutter: Length,
    /// From the edge of the page to the header and the footer.
    pub header_distance: Length,
    pub footer_distance: Length,
    pub header: HeaderFooter,
    pub footer: HeaderFooter,
    pub first_page_differs: bool,
    pub columns: Columns,
    pub background: Option<Color>,
    pub borders: Option<PageBorders>,
    pub number_format: NumberFormat,
    /// Restarts page numbers at this value.
    pub number_start: Option<u32>,
    pub line_numbering: Option<LineNumbering>,
}

/// `None` repeats the previous section; an empty list shows nothing.
/// `even` counts only when [`crate::Settings::even_odd_headers`] is on, `first` when `first_page_differs` is.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct HeaderFooter {
    pub default: Option<Vec<Arc<Block>>>,
    pub first: Option<Vec<Arc<Block>>>,
    pub even: Option<Vec<Arc<Block>>>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Columns {
    pub count: u8,
    pub gap: Length,
    /// Width and following gap of each column when they are not equal; empty otherwise.
    pub widths: Vec<(Length, Length)>,
    pub separator: Option<Border>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct PageBorders {
    pub top: Option<Border>,
    pub right: Option<Border>,
    pub bottom: Option<Border>,
    pub left: Option<Border>,
    pub from_text: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct LineNumbering {
    pub every: u32,
    pub start: u32,
    pub distance: Length,
    pub restart: crate::Restart,
}

impl PageSetup {
    pub fn orientation(&self) -> Orientation {
        if self.size.width > self.size.height { Orientation::Landscape } else { Orientation::Portrait }
    }
    pub fn text_width(&self) -> Length {
        self.size.width - self.margins.left - self.margins.right - self.gutter
    }
}

impl Default for Columns {
    fn default() -> Self {
        Self { count: 1, gap: Length::cm(1.25), widths: Vec::new(), separator: None }
    }
}

impl Default for PageSetup {
    /// A4, 2.5 cm margins.
    fn default() -> Self {
        Self {
            size: Size::new(Length::mm(210.0), Length::mm(297.0)),
            margins: Insets::all(Length::cm(2.5)),
            gutter: Length::ZERO,
            header_distance: Length::cm(1.25),
            footer_distance: Length::cm(1.25),
            header: HeaderFooter::default(),
            footer: HeaderFooter::default(),
            first_page_differs: false,
            columns: Columns::default(),
            background: None,
            borders: None,
            number_format: NumberFormat::Decimal,
            number_start: None,
            line_numbering: None,
        }
    }
}

impl Default for Section {
    fn default() -> Self {
        Self {
            id: NodeId::new(),
            start: SectionStart::NewPage,
            page: PageSetup::default(),
            blocks: vec![Arc::new(Block::Paragraph(Paragraph::default()))],
        }
    }
}
