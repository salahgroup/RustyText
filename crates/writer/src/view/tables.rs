//! Cells on the page: the rectangle of a selection, and the column borders that can be dragged.

use crate::session::Session;
use rt_core::{Length, Rect};
use rt_document::{Block, Document, Position, Step, Story, Table};
use rt_layout::Layout;

/// A rectangle of grid cells of one table.
#[derive(Clone, PartialEq, Debug)]
pub struct Cells {
    pub story: Story,
    pub table: Vec<Step>,
    pub rows: (usize, usize),
    pub columns: (usize, usize),
}

pub fn table_at<'a>(doc: &'a Document, story: Story, path: &[Step]) -> Option<&'a Table> {
    let (last, prefix) = path.split_last()?;
    let Step::Block(index) = *last else { return None };
    let block: &Block = if let Some((Step::Cell { row, cell }, outer)) = prefix.split_last() {
        table_at(doc, story, outer)?.rows.get(*row)?.cells.get(*cell)?.blocks.get(index)?
    } else {
        match story {
            Story::Body => crate::text::body(doc).nth(index)?,
            Story::Header { section, variant } => doc.sections.get(section)?.page.header.get(variant)?.get(index)?,
            Story::Footer { section, variant } => doc.sections.get(section)?.page.footer.get(variant)?.get(index)?,
            Story::Note(id) => doc.notes.get(&id)?.blocks.get(index)?,
            Story::Comment(_) | Story::Frame(_) => return None,
        }
    };
    block.as_table()
}

/// First grid column of a cell and how many it covers.
pub fn columns_of(table: &Table, row: usize, cell: usize) -> (usize, usize) {
    let Some(row) = table.rows.get(row) else { return (0, 1) };
    let start = row.cells.iter().take(cell).map(|c| usize::from(c.span.max(1))).sum();
    (start, row.cells.get(cell).map_or(1, |c| usize::from(c.span.max(1))))
}

fn cell_step(path: &[Step], depth: usize) -> Option<(usize, usize)> {
    match path.get(depth) {
        Some(Step::Cell { row, cell }) => Some((*row, *cell)),
        _ => None,
    }
}

/// The cells covered when the two ends of the selection are in different cells of a table.
pub fn selected_cells(session: &Session) -> Option<Cells> {
    let (a, b): (&Position, &Position) = (&session.range().anchor, &session.range().head);
    if a.story != b.story {
        return None;
    }
    let common = a.path.iter().zip(&b.path).take_while(|(x, y)| x == y).count();
    let (first, second) = (cell_step(&a.path, common)?, cell_step(&b.path, common)?);
    let path = a.path.get(..common)?.to_vec();
    let table = table_at(session.doc(), a.story, &path)?;
    let (x, w) = columns_of(table, first.0, first.1);
    let (y, h) = columns_of(table, second.0, second.1);
    let rows = (first.0.min(second.0), first.0.max(second.0) + 1);
    Some(Cells { story: a.story, table: path, rows, columns: (x.min(y), (x + w).max(y + h)) })
}

/// Cell areas of a page, each with its table and its place in it.
pub fn areas(layout: &Layout, page: usize) -> Vec<(Story, Vec<Step>, usize, usize, Rect)> {
    let mut out: Vec<(Story, Vec<Step>, usize, usize, Rect)> = Vec::new();
    for text in layout.text_areas(page) {
        // The innermost cell of the path is the one the area belongs to.
        let Some(depth) = text.path.iter().rposition(|s| matches!(s, Step::Cell { .. })) else { continue };
        let Some((row, cell)) = cell_step(&text.path, depth) else { continue };
        let table = text.path.get(..depth).unwrap_or_default().to_vec();
        if !out.iter().any(|o| o.0 == text.story && o.1 == table && (o.2, o.3) == (row, cell)) {
            out.push((text.story, table, row, cell, text.area));
        }
    }
    out
}

pub fn cell_rects(layout: &Layout, page: usize, cells: &Cells) -> Vec<Rect> {
    let inside = |(story, table, row, _, _): &(Story, Vec<Step>, usize, usize, Rect)| {
        *story == cells.story && *table == cells.table && *row >= cells.rows.0 && *row < cells.rows.1
    };
    // Grid columns follow from the cells of the same row to the left.
    let all: Vec<_> = areas(layout, page).into_iter().filter(inside).collect();
    let left = all.iter().map(|a| a.4.origin.x).min().unwrap_or(Length::ZERO);
    let mut rows: std::collections::BTreeMap<usize, Vec<Rect>> = Default::default();
    all.iter().for_each(|a| rows.entry(a.2).or_default().push(a.4));
    let mut out = Vec::new();
    for mut row in rows.into_values() {
        row.sort_by_key(|r| r.origin.x);
        let skipped = usize::from(row.first().is_some_and(|r| r.origin.x > left));
        out.extend(row.into_iter().enumerate().filter(|(i, _)| (cells.columns.0..cells.columns.1).contains(&(i + skipped))).map(|r| r.1));
    }
    out
}
