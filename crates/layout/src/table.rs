//! Column widths, cells and row heights of a table.

use crate::compat;
use crate::fields::PageContext;
use crate::limits;
use crate::measure::Measurer;
use crate::numbering::MAX_DEPTH;
use crate::units::{Unit, close_cell, stack};
use rt_core::{Color, Insets, Length, NodeId};
use rt_document::{Alignment, Block, Border, BorderStyle, Cell, CellMerge, CellVertical, Shading, Table, TableWidth};

/// Grid columns beyond this are ignored.
const MAX_COLUMNS: usize = 1024;

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct CellBox {
    /// Index in the row of the document.
    pub cell: usize,
    /// Row of the document, for the part of a merged cell that goes on in a later row.
    pub origin: Option<usize>,
    pub x: Length,
    pub width: Length,
    pub pad: Insets,
    pub vertical: CellVertical,
    pub units: Vec<Unit>,
    pub content: Length,
    pub shading: Option<Color>,
    /// Top, right, bottom, left.
    pub borders: [Option<Border>; 4],
    /// Rows covered by a vertical merge; 0 for a cell hidden under one.
    pub rows: usize,
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct RowBox {
    pub cells: Vec<CellBox>,
    pub height: Length,
    pub exact: bool,
    pub cant_split: bool,
    /// A vertical merge goes on into the next row.
    pub joined: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct TableBox {
    pub id: NodeId,
    /// Left edge from the left of the room given.
    pub left: Length,
    pub width: Length,
    pub rows: Vec<RowBox>,
    /// Number of first rows repeated on each page.
    pub header_rows: usize,
    /// Room kept above and below the table, added to that of the paragraphs around it.
    pub space: (Length, Length),
}

impl TableBox {
    pub(crate) fn header_height(&self) -> Length {
        self.rows.iter().take(self.header_rows).map(|r| r.height).sum()
    }
}

/// Word's usual cell margins: 0.19 cm left and right.
pub(crate) fn default_padding() -> Insets {
    let side = Length::twips(108);
    Insets { top: Length::ZERO, right: side, bottom: Length::ZERO, left: side }
}

fn visible(border: Option<Border>) -> Option<Border> {
    border.filter(|b| b.style != BorderStyle::None && b.width > Length::ZERO)
}

fn stronger(a: Option<Border>, b: Option<Border>) -> Option<Border> {
    match (visible(a), visible(b)) {
        (Some(a), Some(b)) => Some(if b.width > a.width { b } else { a }),
        (a, b) => a.or(b),
    }
}

fn shade(shading: &Shading) -> Option<Color> {
    let pattern = u32::from(shading.pattern.min(100));
    match (shading.fill, shading.foreground) {
        (fill, Some(over)) if pattern > 0 => {
            let under = fill.unwrap_or(Color::WHITE);
            let mix = |a: u8, b: u8| ((u32::from(a) * (100 - pattern) + u32::from(b) * pattern) / 100) as u8;
            Some(Color::rgb(mix(under.r, over.r), mix(under.g, over.g), mix(under.b, over.b)))
        }
        (fill, _) => fill,
    }
}

/// First grid column of each cell of each row.
fn starts(table: &Table) -> Vec<Vec<usize>> {
    table
        .rows
        .iter()
        .map(|row| {
            let mut at = 0;
            row.cells
                .iter()
                .take(MAX_COLUMNS)
                .map(|c| {
                    let start = at;
                    at = (at + usize::from(c.span.max(1))).min(MAX_COLUMNS);
                    start
                })
                .collect()
        })
        .collect()
}

pub(crate) fn measure(m: &mut Measurer<'_>, table: &Table, room: Length, page: &PageContext<'_>, depth: usize) -> TableBox {
    let starts = starts(table);
    let widths = if depth < MAX_DEPTH { columns(m, table, &starts, room, page) } else { Vec::new() };
    let width: Length = widths.iter().copied().sum();
    let edge = |i: usize| widths.iter().take(i).copied().sum::<Length>();
    let left = match table.props.alignment {
        Some(Alignment::Center) => (room - width) / 2,
        Some(Alignment::End) => room - width,
        _ => limits::length(table.props.indent),
    };
    let mut rows = Vec::with_capacity(table.rows.len());
    let limit = if depth < MAX_DEPTH { table.rows.len() } else { 0 };
    for (r, row) in table.rows.iter().take(limit).enumerate() {
        let mut cells = Vec::with_capacity(row.cells.len());
        for (c, cell) in row.cells.iter().take(MAX_COLUMNS).enumerate() {
            let start = starts.get(r).and_then(|s| s.get(c)).copied().unwrap_or(0);
            let end = start + usize::from(cell.span.max(1));
            let mut x = edge(start);
            let cell_width = edge(end.min(widths.len())) - x;
            if table.props.right_to_left {
                x = width - x - cell_width;
            }
            let mut pad = limits::insets(cell.padding.or(table.props.padding).unwrap_or_else(default_padding));
            let merged = merged_rows(table, &starts, r, c);
            let borders = borders(table, &starts, r, c, merged.max(1));
            clear_of_lines(&mut pad, borders, table.props.spacing > Length::ZERO, compat::word(m.env.doc));
            let inner = (cell_width - pad.left - pad.right).max(Length::pt(1.0));
            let (units, content) = if merged == 0 {
                (Vec::new(), Length::ZERO)
            } else {
                close_cell(stack(cell.blocks.iter().map(|b| m.block(b, inner, page, depth + 1))))
            };
            let shading = cell.shading.as_ref().and_then(shade).or_else(|| shade(&table.props.shading));
            cells.push(CellBox {
                cell: c,
                origin: None,
                x,
                width: cell_width,
                pad,
                vertical: cell.vertical,
                units,
                content,
                shading,
                borders,
                rows: merged,
            });
        }
        rows.push(RowBox { cells, height: Length::ZERO, exact: row.exact, cant_split: row.cant_split, joined: false });
    }
    heights(table, &mut rows);
    let header_rows = table.rows.iter().take(rows.len()).take_while(|r| r.header).count();
    let space = m.env.doc.meta.custom.get(&format!("rt:table-space:{}", table.id.0));
    let space = space.and_then(|v| v.split_once(' ')).map_or_else(Default::default, |(above, below)| {
        let length = |v: &str| limits::size(Length(v.parse().unwrap_or(0)));
        (length(above), length(below))
    });
    TableBox { id: table.id, left, width, rows, header_rows, space }
}

/// Moves the text clear of the vertical lines, as LibreOffice does: by half of a shared one, all of its own.
/// A Word document keeps the width of the text and only shifts it.
fn clear_of_lines(pad: &mut Insets, borders: [Option<Border>; 4], apart: bool, word: bool) {
    let room = |b: Option<Border>| b.map_or(Length::ZERO, |b| b.width / if apart { 1 } else { 2 });
    let (left, right) = (room(borders[3]), room(borders[1]));
    pad.left += left;
    pad.right = if word { (pad.right - left).max(Length::ZERO) } else { pad.right + right };
}

/// Rows a cell covers: 0 when it continues a merge from above.
fn merged_rows(table: &Table, starts: &[Vec<usize>], r: usize, c: usize) -> usize {
    let Some(cell) = table.rows.get(r).and_then(|row| row.cells.get(c)) else { return 1 };
    let at = starts.get(r).and_then(|s| s.get(c)).copied();
    let continues = |row: usize| {
        let found = starts.get(row).and_then(|s| s.iter().position(|&x| Some(x) == at));
        let below = found.and_then(|i| table.rows.get(row)?.cells.get(i));
        below.is_some_and(|b| b.merge == CellMerge::Continue && b.span == cell.span)
    };
    if cell.merge == CellMerge::Continue && r > 0 && covers(table, starts, r - 1, at, cell) {
        return 0;
    }
    1 + (r + 1..table.rows.len()).take_while(|&row| continues(row)).count()
}

/// True when the cell above at the same place belongs to a merge.
fn covers(table: &Table, starts: &[Vec<usize>], above: usize, at: Option<usize>, cell: &Cell) -> bool {
    let found = starts.get(above).and_then(|s| s.iter().position(|&x| Some(x) == at));
    let over = found.and_then(|i| table.rows.get(above)?.cells.get(i));
    over.is_some_and(|o| o.merge != CellMerge::None && o.span == cell.span)
}

/// Borders of a cell, the wider of its own and its neighbour's on each shared edge.
fn borders(table: &Table, starts: &[Vec<usize>], r: usize, c: usize, rows: usize) -> [Option<Border>; 4] {
    let props = &table.props.borders;
    let Some(cell) = table.rows.get(r).and_then(|row| row.cells.get(c)) else { return [None; 4] };
    let last_row = r + rows >= table.rows.len();
    let count = table.rows.get(r).map_or(0, |row| row.cells.len());
    let own =
        |edge: Option<Border>, outer: bool, around: Option<Border>, inside: Option<Border>| edge.or(if outer { around } else { inside });
    let mut top = own(cell.borders.top, r == 0, props.top, props.inside_horizontal);
    let mut right = own(cell.borders.end, c + 1 == count, props.end, props.inside_vertical);
    let mut bottom = own(cell.borders.bottom, last_row, props.bottom, props.inside_horizontal);
    let mut left = own(cell.borders.start, c == 0, props.start, props.inside_vertical);
    let at = starts.get(r).and_then(|s| s.get(c)).copied().unwrap_or(0);
    let neighbour = |row: usize| {
        let i = starts.get(row)?.iter().position(|&x| x == at)?;
        table.rows.get(row)?.cells.get(i)
    };
    if table.props.spacing > Length::ZERO {
        return sides([top, right, bottom, left], table.props.right_to_left);
    }
    if let Some(above) = r.checked_sub(1).and_then(neighbour) {
        top = stronger(top, above.borders.bottom);
    }
    if let Some(below) = neighbour(r + rows) {
        bottom = stronger(bottom, below.borders.top);
    }
    if let Some(before) = c.checked_sub(1).and_then(|i| table.rows.get(r)?.cells.get(i)) {
        left = stronger(left, before.borders.end);
    }
    if let Some(after) = table.rows.get(r).and_then(|row| row.cells.get(c + 1)) {
        right = stronger(right, after.borders.start);
    }
    sides([top, right, bottom, left], table.props.right_to_left)
}

/// Top, right, bottom, left as drawn.
fn sides(borders: [Option<Border>; 4], right_to_left: bool) -> [Option<Border>; 4] {
    let sane = |b: Option<Border>| visible(b).map(|b| Border { width: limits::size(b.width), padding: limits::size(b.padding), ..b });
    let sides = borders.map(sane);
    if right_to_left { [sides[0], sides[3], sides[2], sides[1]] } else { sides }
}

fn heights(table: &Table, rows: &mut [RowBox]) {
    let width = |b: Option<Border>| b.map_or(Length::ZERO, |b| b.width);
    // Borders that are not shared each take their room.
    let apart = table.props.spacing > Length::ZERO;
    let needed =
        |c: &CellBox| c.content + c.pad.top + c.pad.bottom + width(c.borders[0]) + if apart { width(c.borders[2]) } else { Length::ZERO };
    for (row, source) in rows.iter_mut().zip(&table.rows) {
        let content = row.cells.iter().filter(|c| c.rows == 1).map(needed).max().unwrap_or_default();
        let given = limits::size(source.height.unwrap_or_default());
        row.height = if source.exact && given > Length::ZERO { given } else { content.max(given) };
    }
    // The line under the table takes its room below the last row: no row after it counts it.
    let count = rows.len();
    let under = rows.iter().enumerate().flat_map(|(r, row)| row.cells.iter().filter(move |c| r + c.rows == count));
    let under = under.map(|c| width(c.borders[2])).max().unwrap_or_default();
    if let Some(last) = rows.last_mut().filter(|row| !apart && !row.exact) {
        last.height += under;
    }
    // A merged cell taller than its rows stretches the last of them.
    for r in 0..rows.len() {
        let spans: Vec<(usize, Length)> =
            rows.get(r).map(|row| row.cells.iter().filter(|c| c.rows > 1).map(|c| (c.rows, needed(c))).collect()).unwrap_or_default();
        for (count, need) in spans {
            let end = (r + count).min(rows.len());
            rows.iter_mut().take(end - 1).skip(r).for_each(|row| row.joined = true);
            let have: Length = rows.iter().take(end).skip(r).map(|row| row.height).sum();
            if let Some(last) = rows.get_mut(end - 1)
                && need > have
                && !last.exact
            {
                last.height += need - have;
            }
        }
    }
}

/// Width of each grid column.
fn columns(m: &mut Measurer<'_>, table: &Table, starts: &[Vec<usize>], room: Length, page: &PageContext<'_>) -> Vec<Length> {
    let count = table
        .rows
        .iter()
        .zip(starts)
        .filter_map(|(row, s)| Some(s.last()? + usize::from(row.cells.last()?.span.max(1))))
        .max()
        .unwrap_or(0)
        .max(table.grid.len())
        .min(MAX_COLUMNS);
    if count == 0 {
        return Vec::new();
    }
    let grid: Vec<Length> = (0..count).map(|i| limits::size(table.grid.get(i).copied().unwrap_or_default())).collect();
    let total: Length = grid.iter().copied().sum();
    let wanted = match table.props.width {
        TableWidth::Fixed(w) if w > Length::ZERO => Some(limits::size(w)),
        TableWidth::Relative(share) => Some(room.scale(share.clamp(0.01, 4.0))),
        _ => None,
    };
    if table.props.autofit || total == Length::ZERO {
        return autofit(m, table, starts, wanted, room, page, count);
    }
    match wanted {
        Some(w) if (w - total).abs() > Length::pt(0.5) => grid.iter().map(|g| g.scale(w.0 as f64 / total.0 as f64)).collect(),
        _ => grid,
    }
}

/// Columns follow the content: everyone gets its longest word, the rest is shared by need.
fn autofit(
    m: &mut Measurer<'_>,
    table: &Table,
    starts: &[Vec<usize>],
    wanted: Option<Length>,
    room: Length,
    page: &PageContext<'_>,
    count: usize,
) -> Vec<Length> {
    let mut min = vec![Length::pt(2.0); count];
    let mut max = min.clone();
    for (row, starts) in table.rows.iter().zip(starts) {
        for (cell, &start) in row.cells.iter().zip(starts).filter(|c| c.0.span <= 1) {
            let pad = cell.padding.or(table.props.padding).unwrap_or_else(default_padding);
            for block in &cell.blocks {
                let Block::Paragraph(p) = &**block else { continue };
                let (low, high) = m.widths(p, page);
                if let (Some(a), Some(b)) = (min.get_mut(start), max.get_mut(start)) {
                    *a = (*a).max(low + pad.left + pad.right);
                    *b = (*b).max(high + pad.left + pad.right);
                }
            }
        }
    }
    let (low, high): (Length, Length) = (min.iter().copied().sum(), max.iter().copied().sum());
    let target = wanted.unwrap_or_else(|| high.min(room)).max(low.min(room));
    if target >= high {
        return max.iter().map(|w| w.scale(target.0 as f64 / high.0.max(1) as f64)).collect();
    }
    let share = ((target - low).0 as f64 / (high - low).0.max(1) as f64).clamp(0.0, 1.0);
    let squeeze = (target.0 as f64 / low.0.max(1) as f64).min(1.0);
    min.iter().zip(&max).map(|(&a, &b)| a.scale(squeeze) + (b - a).scale(share)).collect()
}
