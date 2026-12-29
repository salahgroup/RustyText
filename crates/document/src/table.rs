use crate::{
    Alignment, Block, Borders, HorizontalAlign, HorizontalFrom, Paragraph, Revision, Shading, StyleId, VerticalAlign, VerticalFrom,
};
use rt_core::{Insets, Length, NodeId};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Table {
    pub id: NodeId,
    pub style: Option<StyleId>,
    pub props: TableProps,
    /// Width of each column of the grid.
    pub grid: Vec<Length>,
    pub rows: Vec<Row>,
    /// Set for a floating table, around which text flows.
    pub position: Option<TablePosition>,
}

/// Where a floating table sits.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct TablePosition {
    pub horizontal: (HorizontalFrom, HorizontalAlign),
    pub vertical: (VerticalFrom, VerticalAlign),
    /// Gap kept between the table and the text around it.
    pub distance: Insets,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct TableProps {
    pub width: TableWidth,
    pub alignment: Option<Alignment>,
    pub indent: Length,
    pub borders: Borders,
    pub shading: Shading,
    /// Default inner margins of the cells.
    pub padding: Option<Insets>,
    /// Gap between cells; zero makes neighbours share their border.
    pub spacing: Length,
    /// Widths follow the content instead of the grid.
    pub autofit: bool,
    pub right_to_left: bool,
}

#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum TableWidth {
    #[default]
    Auto,
    Fixed(Length),
    /** Share of the text width, 1.0 being all of it. */
    Relative(f64),
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Row {
    /// Minimum height, or exact height when `exact`.
    pub height: Option<Length>,
    pub exact: bool,
    /// Repeated at the top of each page; only for the first rows.
    pub header: bool,
    pub cant_split: bool,
    /// Tracked insertion or deletion of the whole row.
    pub revision: Option<Revision>,
    pub cells: Vec<Cell>,
}

/// Cells cover the grid from left to right. A vertical merge is a [`CellMerge::Start`] with a
/// [`CellMerge::Continue`] of the same span below it in each following row.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Cell {
    pub id: NodeId,
    /// Number of grid columns covered, at least 1.
    pub span: u16,
    pub merge: CellMerge,
    pub borders: Borders,
    pub shading: Option<Shading>,
    pub padding: Option<Insets>,
    pub vertical: CellVertical,
    pub blocks: Vec<Arc<Block>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum CellMerge {
    #[default]
    None,
    Start,
    Continue,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum CellVertical {
    #[default]
    Top,
    Center,
    Bottom,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            id: NodeId::new(),
            span: 1,
            merge: CellMerge::None,
            borders: Borders::default(),
            shading: None,
            padding: None,
            vertical: CellVertical::Top,
            blocks: vec![Arc::new(Block::Paragraph(Paragraph::default()))],
        }
    }
}

impl Table {
    /// Empty table of equal columns over `width`.
    pub fn new(rows: usize, columns: usize, width: Length) -> Self {
        let columns = columns.max(1);
        Self {
            id: NodeId::new(),
            style: None,
            props: TableProps { width: TableWidth::Fixed(width), ..TableProps::default() },
            grid: vec![width / columns as i64; columns],
            rows: (0..rows.max(1)).map(|_| Row { cells: (0..columns).map(|_| Cell::default()).collect(), ..Row::default() }).collect(),
            position: None,
        }
    }
}
