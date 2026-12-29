//! Vertical merges cut between two columns: each side shows the cell over its own rows, and what did not
//! fit above goes on below.

use crate::table::{CellBox, TableBox};
use rt_core::Length;
use rt_document::CellVertical;
use std::collections::HashMap;
use std::sync::Arc;

/// Units already shown of each cell that was cut, by the row where its merge starts and its place in it.
pub(crate) type Shown = HashMap<(usize, usize), usize>;

/// The table as the rows `from..to` show it on one column.
pub(crate) fn slice(table: &Arc<TableBox>, from: usize, to: usize, shown: &mut Shown) -> Arc<TableBox> {
    let cut = |(origin, rows): (usize, usize)| rows > 1 && origin + rows > from && (origin < from || origin + rows > to);
    let crossing: Vec<(usize, usize)> = table
        .rows
        .iter()
        .take(to)
        .enumerate()
        .flat_map(|(r, row)| row.cells.iter().enumerate().filter(move |(_, c)| cut((r, c.rows))).map(move |(i, _)| (r, i)))
        .collect();
    if crossing.is_empty() {
        return table.clone();
    }
    let mut out = TableBox::clone(table);
    for (origin, index) in crossing {
        let Some(cell) = table.rows.get(origin).and_then(|r| r.cells.get(index)) else { continue };
        let start = origin.max(from);
        let stop = (origin + cell.rows).min(to);
        let height: Length = table.rows.iter().take(stop).skip(start).map(|r| r.height).sum();
        let last = stop == origin + cell.rows;
        let part = part(cell, origin, stop - start, (!last).then_some(height), shown.entry((origin, index)).or_default());
        let Some(row) = out.rows.get_mut(start) else { continue };
        // The first row of a later part holds a hidden cell at the same place.
        let place = if start == origin { Some(index) } else { row.cells.iter().position(|c| c.rows == 0 && c.x == part.x) };
        if let Some(slot) = place.and_then(|i| row.cells.get_mut(i)) {
            *slot = part;
        }
    }
    Arc::new(out)
}

/// The next units of `cell`: all of them, or those that fit in `height`.
fn part(cell: &CellBox, origin: usize, rows: usize, height: Option<Length>, shown: &mut usize) -> CellBox {
    let rest = cell.units.get(*shown..).unwrap_or_default();
    let start = rest.first().map_or(Length::ZERO, |u| u.top);
    let room = height.map(|h| h - cell.pad.top - cell.pad.bottom);
    let count = rest.iter().take_while(|u| room.is_none_or(|room| u.top + u.height - start <= room)).count();
    let mut units = rest.get(..count).unwrap_or_default().to_vec();
    // A later part starts at its top; the first keeps the space above its text.
    if *shown > 0 {
        units.iter_mut().for_each(|u| u.top -= start);
    }
    *shown += count;
    let content = units.last().map_or(Length::ZERO, |u| u.top + u.height - units.first().map_or(Length::ZERO, |f| f.top));
    CellBox { rows, units, content, origin: Some(origin), vertical: CellVertical::Top, ..cell.clone() }
}
