//! A flow of text being read, with the tables that `\cell` and `\row` cut out of it.

use crate::build::{self, MAX_COLUMNS, MAX_TABLE_DEPTH};
use rt_core::{Length, NodeId};
use rt_document::{Block, Borders, Cell, CellMerge, CellVertical, Paragraph, Row, Shading, Table, TableProps, TableWidth};
use std::sync::Arc;

#[derive(Default, Clone)]
pub(super) struct CellDef {
    /// Right edge in twips, from the margin.
    pub right: i32,
    pub merge: CellMerge,
    /// `\clmrg`: this cell joins the one on its left.
    pub joined: bool,
    pub shading: Option<Shading>,
    pub borders: Borders,
    pub vertical: CellVertical,
}

/// What `\trowd` and the cell words describe.
#[derive(Default, Clone)]
pub(super) struct RowDef {
    pub left: i32,
    pub cells: Vec<CellDef>,
    /// Description of the cell that the next `\cellx` closes.
    pub pending: CellDef,
    pub header: bool,
    pub keep: bool,
    /// Negative for an exact height.
    pub height: i32,
}

struct ReadRow {
    def: RowDef,
    cells: Vec<Vec<Arc<Block>>>,
}

#[derive(Default)]
struct Level {
    cell: Vec<Arc<Block>>,
    cells: Vec<Vec<Arc<Block>>>,
    rows: Vec<ReadRow>,
}

#[derive(Default)]
pub(super) struct Story {
    blocks: Vec<Arc<Block>>,
    /// The paragraph being read; its runs still hold raw RTF formats.
    pub para: Paragraph,
    levels: Vec<Level>,
    /// Number of paragraphs finished.
    pub serial: usize,
}

impl Story {
    fn set_level(&mut self, level: usize) {
        let level = level.min(MAX_TABLE_DEPTH);
        while self.levels.len() > level {
            self.close_table();
        }
        while self.levels.len() < level {
            self.levels.push(Level::default());
        }
    }

    fn sink(&mut self) -> &mut Vec<Arc<Block>> {
        match self.levels.last_mut() {
            Some(level) => &mut level.cell,
            None => &mut self.blocks,
        }
    }

    pub fn push(&mut self, level: usize, p: Paragraph) {
        self.set_level(level);
        self.sink().push(build::paragraph_block(p));
        self.serial += 1;
    }

    pub fn end_cell(&mut self, level: usize) {
        self.set_level(level.max(1));
        if let Some(l) = self.levels.last_mut().filter(|l| l.cells.len() < MAX_COLUMNS) {
            let cell = std::mem::take(&mut l.cell);
            l.cells.push(cell);
        }
    }

    pub fn end_row(&mut self, level: usize, def: RowDef) {
        self.set_level(level.max(1));
        if let Some(l) = self.levels.last_mut() {
            if !l.cell.is_empty() {
                let cell = std::mem::take(&mut l.cell);
                l.cells.push(cell);
            }
            if !l.cells.is_empty() && l.rows.len() < 20_000 {
                let cells = std::mem::take(&mut l.cells);
                l.rows.push(ReadRow { def, cells });
            }
            l.cells.clear();
        }
    }

    fn close_table(&mut self) {
        let Some(mut level) = self.levels.pop() else { return };
        // Cells left open by a truncated file still count.
        if !level.cell.is_empty() {
            level.cells.push(std::mem::take(&mut level.cell));
        }
        if !level.cells.is_empty() {
            level.rows.push(ReadRow { def: RowDef::default(), cells: std::mem::take(&mut level.cells) });
        }
        if let Some(table) = table(level.rows) {
            self.sink().push(Arc::new(Block::Table(table)));
        }
    }

    pub fn finish(mut self) -> Vec<Arc<Block>> {
        self.set_level(0);
        self.blocks
    }

    /// The blocks so far, for a section that ends here.
    pub fn take_blocks(&mut self) -> Vec<Arc<Block>> {
        self.set_level(0);
        std::mem::take(&mut self.blocks)
    }
}

/// Left and right edge of each cell, with a definition made up for cells that lack one.
fn edges(row: &ReadRow) -> Vec<(i32, i32, CellDef)> {
    let mut left = row.def.left;
    let mut out: Vec<(i32, i32, CellDef)> = Vec::new();
    for i in 0..row.cells.len() {
        let def = row.def.cells.get(i).cloned().unwrap_or_else(|| CellDef { right: left.saturating_add(2_000), ..CellDef::default() });
        let right = def.right.max(left.saturating_add(1));
        out.push((left, right, def));
        left = right;
    }
    out
}

fn table(rows: Vec<ReadRow>) -> Option<Table> {
    let all: Vec<_> = rows.iter().map(edges).collect();
    let mut bounds: Vec<i32> = all.iter().flatten().flat_map(|c| [c.0, c.1]).collect();
    bounds.sort_unstable();
    // Edges a few twips apart are the same column edge.
    bounds.dedup_by(|b, a| b.saturating_sub(*a) <= 15);
    bounds.truncate(MAX_COLUMNS + 1);
    if bounds.len() < 2 {
        return None;
    }
    let column = |x: i32| bounds.partition_point(|&b| b <= x.saturating_add(7)).saturating_sub(1);
    let last = bounds.len() - 1;
    let mut out = Vec::new();
    for (row, cells) in rows.into_iter().zip(all) {
        let mut made: Vec<Cell> = Vec::new();
        let mut at = 0;
        for ((left, right, def), blocks) in cells.into_iter().zip(row.cells) {
            let (start, end) = (column(left).max(at), column(right).min(last));
            if start > at {
                made.push(Cell { span: (start - at) as u16, ..Cell::default() });
                at = start;
            }
            if def.joined
                && let Some(previous) = made.last_mut()
            {
                previous.span += end.saturating_sub(at) as u16;
                at = end.max(at);
                continue;
            }
            if end <= at {
                continue;
            }
            made.push(Cell {
                span: (end - at) as u16,
                merge: def.merge,
                borders: def.borders,
                shading: def.shading,
                vertical: def.vertical,
                blocks: build::close_blocks(blocks),
                ..Cell::default()
            });
            at = end;
        }
        if at < last {
            made.push(Cell { span: (last - at) as u16, ..Cell::default() });
        }
        let height = row.def.height;
        out.push(Row {
            height: (height != 0).then(|| Length::twips(i64::from(height).abs())),
            exact: height < 0,
            header: row.def.header,
            cant_split: row.def.keep,
            revision: None,
            cells: made,
        });
    }
    let grid: Vec<Length> = bounds.iter().zip(bounds.iter().skip(1)).map(|(&a, &b)| Length::twips(i64::from(b) - i64::from(a))).collect();
    let width = TableWidth::Fixed(grid.iter().copied().sum());
    let indent = Length::twips(i64::from(bounds.first().copied().unwrap_or(0)));
    let props = TableProps { width, indent, ..TableProps::default() };
    Some(Table { id: NodeId::new(), style: None, props, grid, rows: out, position: None })
}
