//! What a selection covers: a stretch of one list of blocks, or a rectangle of cells.

use crate::access;
use rt_document::{Document, Path, Position, Range, Step, Story, Table};

/// One end of a stretch: a block of the list, with the offset when it is a paragraph selected there.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct End {
    pub block: usize,
    /// `None` when the whole block is inside the selection (a table).
    pub offset: Option<usize>,
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Span {
    Text {
        story: Story,
        prefix: Path,
        from: End,
        to: End,
    },
    /// Grid rows and columns, the upper bounds excluded.
    Cells {
        story: Story,
        table: Path,
        rows: (usize, usize),
        columns: (usize, usize),
    },
}

/// Grid column where a cell starts, and its span.
pub(crate) fn columns_of(t: &Table, row: usize, cell: usize) -> (usize, usize) {
    let Some(r) = t.rows.get(row) else { return (0, 1) };
    let start: usize = r.cells.iter().take(cell).map(|c| usize::from(c.span)).sum();
    (start, r.cells.get(cell).map_or(1, |c| usize::from(c.span.max(1))))
}

/// Cells of the rectangle, as row and index in the row.
pub(crate) fn cells_in(t: &Table, rows: (usize, usize), columns: (usize, usize)) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for (r, row) in t.rows.iter().enumerate().take(rows.1).skip(rows.0) {
        let mut at = 0;
        for (c, cell) in row.cells.iter().enumerate() {
            let end = at + usize::from(cell.span.max(1));
            if at < columns.1 && end > columns.0 {
                out.push((r, c));
            }
            at = end;
        }
    }
    out
}

pub(crate) fn span(doc: &Document, range: &Range) -> Span {
    let (a, b) = range.ordered();
    let a = if a.story == b.story { a } else { b };
    let common = a.path.iter().zip(&b.path).take_while(|(x, y)| x == y).count();
    if common == a.path.len() && common == b.path.len() {
        let block = match a.path.last() {
            Some(Step::Block(i)) => *i,
            _ => 0,
        };
        let prefix = a.path[..common.saturating_sub(1)].to_vec();
        let end = |offset| End { block, offset: Some(offset) };
        return Span::Text { story: a.story, prefix, from: end(a.offset), to: end(b.offset) };
    }
    if let (Some(Step::Cell { row: ra, cell: ca }), Some(Step::Cell { row: rb, cell: cb })) = (a.path.get(common), b.path.get(common)) {
        let table = a.path[..common].to_vec();
        if let Some(t) = access::table(doc, a.story, &table) {
            let (x, w) = columns_of(t, *ra, *ca);
            let (y, h) = columns_of(t, *rb, *cb);
            let rows = (*ra.min(rb), *ra.max(rb) + 1);
            return Span::Cells { story: a.story, table, rows, columns: (x.min(y), (x + w).max(y + h)) };
        }
    }
    let end = |p: &Position| match p.path.get(common) {
        Some(Step::Block(i)) => End { block: *i, offset: (p.path.len() == common + 1).then_some(p.offset) },
        _ => End { block: 0, offset: None },
    };
    Span::Text { story: a.story, prefix: a.path[..common].to_vec(), from: end(a), to: end(b) }
}

/// Every paragraph the selection touches, with the selected bytes of each.
pub(crate) fn paragraphs(doc: &Document, span: &Span) -> Vec<(Position, std::ops::Range<usize>)> {
    let mut out = Vec::new();
    let mut add = |story, path: &Path, from: Option<usize>, to: Option<usize>| {
        let at = Position { story, path: path.clone(), offset: 0 };
        if let Some(p) = access::paragraph(doc, &at) {
            let end = to.map_or(p.text.len(), |o| o.min(p.text.len()));
            out.push((at, from.unwrap_or(0).min(end)..end));
        }
    };
    let walk = |story, first: Path, last: Path, add: &mut dyn FnMut(Story, &Path)| {
        let mut at = access::edge_paragraph(doc, story, first, false);
        let stop = access::edge_paragraph(doc, story, last, true);
        while let Some(path) = at {
            add(story, &path);
            if stop.as_ref().is_none_or(|s| path >= *s) {
                break;
            }
            at = access::step_paragraph(doc, story, &path, false);
        }
    };
    match span {
        Span::Text { story, prefix, from, to } => {
            let path = |i| {
                let mut p = prefix.clone();
                p.push(Step::Block(i));
                p
            };
            let (first, last) = (path(from.block), path(to.block));
            walk(*story, first.clone(), last.clone(), &mut |story, at| {
                add(story, at, if *at == first { from.offset } else { None }, if *at == last { to.offset } else { None });
            });
        }
        Span::Cells { story, table, rows, columns } => {
            let Some(t) = access::table(doc, *story, table) else { return out };
            for (row, cell) in cells_in(t, *rows, *columns) {
                let n = t.rows.get(row).and_then(|r| r.cells.get(cell)).map_or(0, |c| c.blocks.len());
                let mut path = table.clone();
                path.extend([Step::Cell { row, cell }, Step::Block(0)]);
                let mut last = path.clone();
                last.pop();
                last.push(Step::Block(n.saturating_sub(1)));
                walk(*story, path, last, &mut |story, at| add(story, at, None, None));
            }
        }
    }
    out
}
