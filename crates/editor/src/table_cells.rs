//! Cells: merging, splitting, sorting, widths, borders and backgrounds.

use crate::Op;
use crate::access;
use crate::select::{cells_in, columns_of};
use crate::table::{MAX_COLUMNS, empty_like};
use rt_core::Length;
use rt_document::{Block, Cell, CellMerge, Row, Table, TableWidth};
use std::collections::BTreeMap;

/// Repairs vertical merges: a continuation needs a start above, a start needs a continuation below.
pub(crate) fn fix_merges(t: &mut Table) {
    let mut above: BTreeMap<usize, u16> = BTreeMap::new();
    for row in &mut t.rows {
        let mut column = 0;
        let mut here = BTreeMap::new();
        for c in &mut row.cells {
            if c.merge == CellMerge::Continue && above.get(&column) != Some(&c.span) {
                c.merge = CellMerge::Start;
            }
            if c.merge != CellMerge::None {
                here.insert(column, c.span);
            }
            column += usize::from(c.span);
        }
        above = here;
    }
    let mut below: BTreeMap<usize, u16> = BTreeMap::new();
    for row in t.rows.iter_mut().rev() {
        let mut column = 0;
        let mut here = BTreeMap::new();
        for c in &mut row.cells {
            if c.merge == CellMerge::Start && below.get(&column) != Some(&c.span) {
                c.merge = CellMerge::None;
            }
            if c.merge == CellMerge::Continue {
                here.insert(column, c.span);
            }
            column += usize::from(c.span);
        }
        below = here;
    }
}

fn is_blank(cell: &Cell) -> bool {
    matches!(cell.blocks.as_slice(), [b] if b.as_paragraph().is_some_and(|p| p.text.is_empty() && p.marks.is_empty()))
}

/// Grows a rectangle until no cell or merge sticks out of it.
fn whole_cells(t: &Table, mut rows: (usize, usize), mut columns: (usize, usize)) -> ((usize, usize), (usize, usize)) {
    loop {
        let before = (rows, columns);
        for (r, c) in cells_in(t, rows, columns) {
            let (at, width) = columns_of(t, r, c);
            columns = (columns.0.min(at), columns.1.max(at + width));
        }
        let continues = |row: usize| {
            cells_in(t, (row, row + 1), columns)
                .iter()
                .any(|&(r, c)| t.rows.get(r).and_then(|r| r.cells.get(c)).is_some_and(|c| c.merge == CellMerge::Continue))
        };
        while rows.0 > 0 && continues(rows.0) {
            rows.0 -= 1;
        }
        while rows.1 < t.rows.len() && continues(rows.1) {
            rows.1 += 1;
        }
        if before == (rows, columns) {
            return (rows, columns);
        }
    }
}

fn merge(t: &mut Table, rows: (usize, usize), columns: (usize, usize)) {
    let (rows, columns) = whole_cells(t, rows, columns);
    let inside = cells_in(t, rows, columns);
    let Some(&(first_row, first_cell)) = inside.first() else { return };
    if inside.len() < 2 {
        return;
    }
    let Some(mut kept) = t.rows.get(first_row).and_then(|r| r.cells.get(first_cell)).cloned() else { return };
    let blocks: Vec<_> = inside
        .iter()
        .filter_map(|&(r, c)| t.rows.get(r)?.cells.get(c))
        .filter(|c| !is_blank(c))
        .flat_map(|c| c.blocks.iter().cloned())
        .collect();
    if !blocks.is_empty() {
        kept.blocks = blocks;
    }
    kept.span = (columns.1 - columns.0) as u16;
    kept.merge = if rows.1 - rows.0 > 1 { CellMerge::Start } else { CellMerge::None };
    for r in rows.0..rows.1 {
        let new = if r == rows.0 { kept.clone() } else { Cell { merge: CellMerge::Continue, span: kept.span, ..empty_like(&kept) } };
        let picked: Vec<usize> = inside.iter().filter(|(row, _)| *row == r).map(|&(_, c)| c).collect();
        if let (Some(&from), Some(row)) = (picked.first(), t.rows.get_mut(r)) {
            row.cells.splice(from..from + picked.len(), [new]);
        }
    }
    fix_merges(t);
}

/// Cuts one cell into `count` side by side, adding grid columns when it is too narrow.
fn split_columns(t: &mut Table, row: usize, cell: usize, count: usize) {
    let (column, width) = columns_of(t, row, cell);
    let extra = count.saturating_sub(width);
    if t.grid.len() + extra > MAX_COLUMNS {
        return;
    }
    if extra > 0 {
        let Some(&old) = t.grid.get(column) else { return };
        let piece = old / (extra as i64 + 1);
        let mut pieces = vec![piece; extra + 1];
        pieces[0] = old - piece * extra as i64;
        t.grid.splice(column..=column, pieces);
        for r in &mut t.rows {
            let mut at = 0;
            for c in &mut r.cells {
                // Grid columns are counted as they were before the cut.
                let span = usize::from(c.span);
                if at <= column && column < at + span {
                    c.span = c.span.saturating_add(extra as u16);
                }
                at += span;
            }
        }
    }
    let Some(r) = t.rows.get_mut(row) else { return };
    let Some(original) = r.cells.get(cell).cloned() else { return };
    let total = usize::from(original.span);
    let cells = (0..count).map(|i| {
        let span = (total / count + usize::from(i < total % count)) as u16;
        let base = if i == 0 { original.clone() } else { empty_like(&original) };
        Cell { span, ..base }
    });
    r.cells.splice(cell..=cell, cells);
}

/// Cuts one cell into `count` stacked ones; the others of its row stretch over the new rows.
fn split_rows(t: &mut Table, row: usize, cell: usize, count: usize) {
    let Some(source) = t.rows.get_mut(row) else { return };
    let new_cells: Vec<Cell> = source
        .cells
        .iter_mut()
        .enumerate()
        .map(|(i, c)| {
            let mut new = empty_like(c);
            if i != cell {
                if c.merge == CellMerge::None {
                    c.merge = CellMerge::Start;
                }
                new.merge = CellMerge::Continue;
            }
            new
        })
        .collect();
    let (height, cant_split) = (source.height, source.cant_split);
    for n in 1..count {
        let cells = new_cells.iter().map(|c| Cell { merge: c.merge, ..empty_like(c) }).collect();
        t.rows.insert(row + n, Row { height, cant_split, cells, ..Row::default() });
    }
    fix_merges(t);
}

/// Text of the cell covering a grid column.
fn key(row: &Row, column: usize) -> String {
    let mut at = 0;
    let cell = row.cells.iter().find(|c| {
        at += usize::from(c.span);
        column < at
    });
    let text = cell.into_iter().flat_map(|c| &c.blocks).filter_map(|b| b.as_paragraph()).map(|p| p.plain_text());
    text.collect::<Vec<_>>().join(" ").trim().to_owned()
}

fn number(text: &str) -> Option<f64> {
    let plain: String = text.chars().filter(|c| !c.is_whitespace()).map(|c| if c == ',' { '.' } else { c }).collect();
    plain.parse().ok().filter(|n: &f64| n.is_finite())
}

/// Numbers come before words and are compared by value.
fn compare(a: &str, b: &str) -> std::cmp::Ordering {
    match (number(a), number(b)) {
        (Some(x), Some(y)) => x.total_cmp(&y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b)),
    }
}

impl Op<'_> {
    pub(crate) fn merge_cells(&mut self) {
        let Some(place) = self.place_in_table() else { return };
        self.edit_table(&place, (place.rows.0, place.columns.0), |t| merge(t, place.rows, place.columns));
    }

    pub(crate) fn split_cell(&mut self, rows: u16, columns: u16) {
        let Some(place) = self.place_in_table() else { return };
        let (rows, columns) = (usize::from(rows.clamp(1, 64)), usize::from(columns.clamp(1, 63)));
        let (row, cell) = (place.row, place.cell);
        self.edit_table(&place, (row, place.columns.0), |t| {
            let merged = t.rows.get(row).and_then(|r| r.cells.get(cell)).is_some_and(|c| c.merge == CellMerge::Start);
            if merged {
                // Splitting a merged cell first gives back the cells it covers.
                let (column, _) = columns_of(t, row, cell);
                for r in t.rows.iter_mut().skip(row + 1) {
                    let mut at = 0;
                    let below = r.cells.iter_mut().find(|c| {
                        at += usize::from(c.span);
                        column < at
                    });
                    match below {
                        Some(c) if c.merge == CellMerge::Continue => c.merge = CellMerge::None,
                        _ => break,
                    }
                }
                fix_merges(t);
                return;
            }
            if rows > 1 {
                split_rows(t, row, cell, rows);
            }
            if columns > 1 {
                split_columns(t, row, cell, columns);
                fix_merges(t);
            }
        });
    }

    pub(crate) fn sort_table(&mut self, column: usize, descending: bool, header: bool) {
        let Some(place) = self.place_in_table() else { return };
        self.edit_table(&place, (place.row, place.columns.0), |t| {
            // Rows bound by a vertical merge cannot be reordered.
            if t.rows.iter().flat_map(|r| &r.cells).any(|c| c.merge != CellMerge::None) {
                return;
            }
            let from = usize::from(header).min(t.rows.len());
            t.rows[from..].sort_by(|a, b| {
                let order = compare(&key(a, column), &key(b, column));
                if descending { order.reverse() } else { order }
            });
        });
    }

    pub(crate) fn column_width(&mut self, column: usize, width: Length) {
        let Some(place) = self.place_in_table() else { return };
        let width = Length(width.0.clamp(Length::mm(1.0).0, Length::cm(200.0).0));
        let caret = self.sel.clone();
        self.edit_table(&place, (place.row, place.columns.0), |t| {
            let Some(w) = t.grid.get_mut(column) else { return };
            *w = width;
            if matches!(t.props.width, TableWidth::Fixed(_)) {
                t.props.width = TableWidth::Fixed(t.grid.iter().copied().sum());
            }
        });
        self.sel = caret;
    }

    /// Changes every selected cell, or the cell of the caret.
    pub(crate) fn each_cell(&mut self, change: &mut dyn FnMut(&mut Cell)) {
        let Some(place) = self.place_in_table() else { return };
        let Some(t) = access::table(self.tx.doc, place.story, &place.path) else { return };
        let cells = cells_in(t, place.rows, place.columns);
        if let Some(Block::Table(t)) = self.tx.block_mut(place.story, &place.path) {
            for (r, c) in cells {
                if let Some(cell) = t.rows.get_mut(r).and_then(|r| r.cells.get_mut(c)) {
                    change(cell);
                }
            }
        }
    }
}
