//! Tables: insertion, rows and columns, moving from cell to cell.

use crate::Op;
use crate::access;
use crate::delete::Refs;
use crate::select::{self, Span, columns_of};
use crate::table_cells::fix_merges;
use rt_core::{Length, NodeId};
use rt_document::{Block, Border, BorderStyle, Borders, Cell, CellMerge, Paragraph, Position, Range, Row, Step, Story, Table};
use std::sync::Arc;

const MAX_ROWS: usize = 2_000;
pub(crate) const MAX_COLUMNS: usize = 63;
const MAX_NESTING: usize = 16;

/// The innermost table around the selection, and the part of it that is selected.
pub(crate) struct Place {
    pub story: Story,
    pub path: Vec<Step>,
    pub rows: (usize, usize),
    pub columns: (usize, usize),
    /// Cell of the caret.
    pub row: usize,
    pub cell: usize,
}

/// A new cell shaped like `like`, holding one empty paragraph of the same style.
pub(crate) fn empty_like(like: &Cell) -> Cell {
    let mut p = Paragraph::default();
    if let Some(first) = like.blocks.iter().find_map(|b| b.as_paragraph()) {
        p.style = first.style.clone();
        p.props = first.props.clone();
        p.mark = first.mark.clone();
    }
    Cell { id: NodeId::new(), merge: CellMerge::None, blocks: vec![Arc::new(Block::Paragraph(p))], ..like.clone() }
}

fn cell_at_column(row: &Row, column: usize) -> Option<&Cell> {
    let mut at = 0;
    row.cells.iter().find(|c| {
        at += usize::from(c.span);
        column < at
    })
}

fn add_row(t: &mut Table, at: usize, like: usize) {
    let Some(source) = t.rows.get(like) else { return };
    let mut column = 0;
    let cells = source
        .cells
        .iter()
        .map(|c| {
            let mut new = empty_like(c);
            // Inside a vertical merge the new row is part of it.
            if t.rows.get(at).and_then(|r| cell_at_column(r, column)).is_some_and(|c| c.merge == CellMerge::Continue) {
                new.merge = CellMerge::Continue;
            }
            column += usize::from(c.span);
            new
        })
        .collect();
    let header = source.header && at < like + 1;
    let row = Row { height: source.height, exact: source.exact, cant_split: source.cant_split, header, cells, revision: None };
    t.rows.insert(at.min(t.rows.len()), row);
}

fn add_column(t: &mut Table, boundary: usize, like: usize) {
    let total: Length = t.grid.iter().copied().sum();
    let width = t.grid.get(like).copied().unwrap_or(Length::cm(2.0));
    t.grid.insert(boundary.min(t.grid.len()), width);
    // The table keeps its width: every column gives up a share.
    let grown: Length = t.grid.iter().copied().sum();
    if grown.0 > 0 && total.0 > 0 {
        let factor = total.0 as f64 / grown.0 as f64;
        t.grid.iter_mut().for_each(|w| *w = w.scale(factor));
    }
    for row in &mut t.rows {
        let mut at = 0;
        let mut index = row.cells.len();
        let mut inside = false;
        for (i, c) in row.cells.iter_mut().enumerate() {
            let end = at + usize::from(c.span);
            if at < boundary && boundary < end {
                c.span = c.span.saturating_add(1);
                inside = true;
                break;
            }
            if at >= boundary {
                index = i;
                break;
            }
            at = end;
        }
        if !inside && let Some(like) = row.cells.get(index.saturating_sub(1)).or_else(|| row.cells.first()) {
            let mut cell = empty_like(like);
            cell.span = 1;
            row.cells.insert(index, cell);
        }
    }
}

fn remove_rows(t: &mut Table, rows: (usize, usize)) {
    // A merge that started in a removed row moves down with its content.
    if let Some(first_kept) = t.rows.get(rows.1) {
        let mut column = 0;
        let moving: Vec<usize> = first_kept
            .cells
            .iter()
            .map(|c| {
                column += usize::from(c.span);
                (column - usize::from(c.span), c.merge)
            })
            .filter(|(_, m)| *m == CellMerge::Continue)
            .map(|(column, _)| column)
            .collect();
        for column in moving {
            let start = (0..rows.1)
                .rev()
                .find(|&r| t.rows.get(r).and_then(|r| cell_at_column(r, column)).is_some_and(|c| c.merge != CellMerge::Continue));
            let Some(start) = start.filter(|s| *s >= rows.0) else { continue };
            let Some(source) = t.rows.get(start).and_then(|r| cell_at_column(r, column)).cloned() else { continue };
            let mut at = 0;
            for c in t.rows.get_mut(rows.1).into_iter().flat_map(|r| &mut r.cells) {
                if at == column {
                    *c = Cell { merge: CellMerge::Start, ..source.clone() };
                }
                at += usize::from(c.span);
            }
        }
    }
    t.rows.drain(rows.0.min(t.rows.len())..rows.1.min(t.rows.len()));
    fix_merges(t);
}

fn remove_columns(t: &mut Table, columns: (usize, usize)) {
    for row in &mut t.rows {
        let mut at = 0;
        row.cells.retain_mut(|c| {
            let (start, end) = (at, at + usize::from(c.span));
            at = end;
            c.span -= end.min(columns.1).saturating_sub(start.max(columns.0)) as u16;
            c.span > 0
        });
    }
    t.grid.drain(columns.0.min(t.grid.len())..columns.1.min(t.grid.len()));
    fix_merges(t);
}

impl Op<'_> {
    pub(crate) fn place_in_table(&self) -> Option<Place> {
        let span = select::span(self.tx.doc, &self.sel);
        let head = &self.sel.head;
        if let Span::Cells { story, table, rows, columns } = span {
            let (row, cell) = head.path.get(table.len()).and_then(|s| match s {
                Step::Cell { row, cell } => Some((*row, *cell)),
                Step::Block(_) => None,
            })?;
            return Some(Place { story, path: table, rows, columns, row, cell });
        }
        let cut = head.path.iter().rposition(|s| matches!(s, Step::Cell { .. }))?;
        let Step::Cell { row, cell } = head.path[cut] else { return None };
        let path = head.path[..cut].to_vec();
        let t = access::table(self.tx.doc, head.story, &path)?;
        let (column, width) = columns_of(t, row, cell);
        Some(Place { story: head.story, path, rows: (row, row + 1), columns: (column, column + width), row, cell })
    }

    /// Changes the table around the selection, then puts the caret on the given grid row and column.
    pub(crate) fn edit_table(&mut self, place: &Place, to: (usize, usize), change: impl FnOnce(&mut Table)) {
        let Some(old) = access::table(self.tx.doc, place.story, &place.path) else { return };
        let mut new = old.clone();
        change(&mut new);
        if new == *old {
            return;
        }
        if new.rows.is_empty() || new.grid.is_empty() {
            return self.delete_table();
        }
        let refs = |t: &Table| Refs::of(&[Arc::new(Block::Table(t.clone()))]);
        let (before, after) = (refs(old), refs(&new));
        let row = to.0.min(new.rows.len() - 1);
        let mut at = 0;
        let cells = new.rows.get(row).map_or(0, |r| r.cells.len());
        let cell = (0..cells)
            .find(|&c| {
                at += new.rows.get(row).and_then(|r| r.cells.get(c)).map_or(0, |c| usize::from(c.span));
                to.1 < at
            })
            .unwrap_or(cells.saturating_sub(1));
        if let Some(block) = self.tx.block_mut(place.story, &place.path) {
            *block = Block::Table(new);
        }
        self.drop_orphans(&before, &after);
        let mut path = place.path.clone();
        path.extend([Step::Cell { row, cell }, Step::Block(0)]);
        self.sel = Range::caret(crate::nav::sanitize(self.tx.doc, &Position { story: place.story, path, offset: 0 }));
    }

    /// Width available where the caret is.
    fn available_width(&self) -> Length {
        if let Some(place) = self.place_in_table()
            && let Some(t) = access::table(self.tx.doc, place.story, &place.path)
        {
            let (from, width) = columns_of(t, place.row, place.cell);
            return t.grid.iter().skip(from).take(width).copied().sum();
        }
        let section = match (self.sel.head.story, self.sel.head.path.first()) {
            (Story::Body, Some(Step::Block(i))) => self.tx.doc.locate(*i).map_or(0, |l| l.0),
            (Story::Header { section, .. } | Story::Footer { section, .. }, _) => section,
            _ => 0,
        };
        self.tx.doc.sections.get(section).map_or(Length::cm(16.0), |s| s.page.text_width())
    }

    pub(crate) fn insert_table(&mut self, rows: usize, columns: usize) {
        let nesting = self.sel.head.path.iter().filter(|s| matches!(s, Step::Cell { .. })).count();
        if rows == 0 || columns == 0 || rows > MAX_ROWS || columns > MAX_COLUMNS || nesting >= MAX_NESTING {
            return;
        }
        self.erase_selection();
        self.sel = Range::caret(self.sel.head.clone());
        let width = self.available_width();
        let mut table = Table::new(rows, columns, width);
        let line = Some(Border { style: BorderStyle::Single, width: Length::pt(0.5), color: None, padding: Length::ZERO });
        table.props.borders = Borders { top: line, end: line, bottom: line, start: line, inside_horizontal: line, inside_vertical: line };
        if self.current().is_some_and(|p| self.sel.head.offset > 0 && !p.text.is_empty()) {
            self.split_paragraph();
        }
        let head = self.sel.head.clone();
        let Some((Step::Block(i), prefix)) = head.path.split_last() else { return };
        self.tx.splice(head.story, prefix, *i, 0, vec![Arc::new(Block::Table(table))]);
        let mut path = prefix.to_vec();
        path.extend([Step::Block(*i), Step::Cell { row: 0, cell: 0 }, Step::Block(0)]);
        self.sel = Range::caret(Position { story: head.story, path, offset: 0 });
    }

    pub(crate) fn insert_row(&mut self, below: bool) {
        let Some(place) = self.place_in_table() else { return };
        let count = place.rows.1.saturating_sub(place.rows.0);
        let at = if below { place.rows.1 } else { place.rows.0 };
        let like = if below { place.rows.1.saturating_sub(1) } else { place.rows.0 };
        self.edit_table(&place, (at, place.columns.0), |t| {
            for n in 0..count.min(MAX_ROWS.saturating_sub(t.rows.len())) {
                // Rows added above push the model row down.
                add_row(t, at + n, if below { like } else { like + n });
            }
            fix_merges(t);
        });
    }

    pub(crate) fn insert_column(&mut self, after: bool) {
        let Some(place) = self.place_in_table() else { return };
        let count = place.columns.1.saturating_sub(place.columns.0);
        let at = if after { place.columns.1 } else { place.columns.0 };
        let like = if after { place.columns.1.saturating_sub(1) } else { place.columns.0 };
        self.edit_table(&place, (place.row, at), |t| {
            for n in 0..count.min(MAX_COLUMNS.saturating_sub(t.grid.len())) {
                add_column(t, at + n, if after { like } else { like + n });
            }
            fix_merges(t);
        });
    }

    pub(crate) fn delete_rows(&mut self) {
        let Some(place) = self.place_in_table() else { return };
        self.edit_table(&place, (place.rows.0, place.columns.0), |t| remove_rows(t, place.rows));
    }

    pub(crate) fn delete_columns(&mut self) {
        let Some(place) = self.place_in_table() else { return };
        self.edit_table(&place, (place.row, place.columns.0), |t| remove_columns(t, place.columns));
    }

    pub(crate) fn delete_table(&mut self) {
        let Some(place) = self.place_in_table() else { return };
        let Some((Step::Block(i), prefix)) = place.path.split_last() else { return };
        self.replace_blocks(place.story, prefix, *i, *i, Vec::new());
        self.caret_at(place.story, prefix, *i, 0);
    }

    pub(crate) fn next_cell(&mut self, back: bool) {
        let Some(place) = self.place_in_table() else { return };
        let Some(t) = access::table(self.tx.doc, place.story, &place.path) else { return };
        let cells: Vec<(usize, usize)> = t
            .rows
            .iter()
            .enumerate()
            .flat_map(|(r, row)| row.cells.iter().enumerate().filter(|(_, c)| c.merge != CellMerge::Continue).map(move |(c, _)| (r, c)))
            .collect();
        let here = cells.iter().position(|&at| at == (place.row, place.cell)).unwrap_or(0);
        let next = if back { here.checked_sub(1) } else { Some(here + 1) };
        let Some(next) = next else { return };
        let target = match cells.get(next) {
            Some(&target) => target,
            None => {
                let rows = t.rows.len();
                if rows >= MAX_ROWS {
                    return;
                }
                self.edit_table(&place, (rows, 0), |t| add_row(t, rows, rows - 1));
                return;
            }
        };
        let mut path = place.path;
        path.extend([Step::Cell { row: target.0, cell: target.1 }, Step::Block(0)]);
        self.sel = Range::caret(crate::nav::sanitize(self.tx.doc, &Position { story: place.story, path, offset: 0 }));
    }
}
