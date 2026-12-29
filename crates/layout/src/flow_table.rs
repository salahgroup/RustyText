//! Puts the rows of a table into columns: rows cut between two pages, headers repeated.

use crate::measure::Measured;
use crate::merged::{self, Shown};
use crate::paginate::Pager;
use crate::place::{self, Target};
use crate::table::{RowBox, TableBox};
use crate::units::{UnitKind, gap};
use rt_core::{Length, Point, Rect};
use rt_document::{Block, Step, Story};
use std::ops::Range;
use std::sync::Arc;

impl Pager<'_, '_> {
    pub(crate) fn table(&mut self, block: &Arc<Block>, path: &[Step]) {
        let width = self.column().1;
        let context = self.context();
        let Measured::Table(table) = self.m.block(block, width, &context, 0) else { return };
        if !self.st.empty {
            self.st.y += gap(self.st.previous.as_deref(), None) + table.space.0;
        }
        let mut row = 0;
        // Units of each cell of the current row already shown.
        let mut done: Vec<usize> = Vec::new();
        let mut headers_here = false;
        let mut shown = Shown::default();
        let mut turns = 0;
        while row < table.rows.len() && turns < 100_000 {
            turns += 1;
            let free = self.st.bottom - self.st.y;
            let end = group_end(&table, row);
            let group: Length = table.rows.get(row..end).unwrap_or_default().iter().map(|r| r.height).sum();
            let Some(current) = table.rows.get(row) else { break };
            // A header alone at the foot of a page is useless: it goes with the first row under it.
            let need = if row == 0 && table.header_rows > 0 { table.header_height() + group } else { group };
            let fresh = self.st.empty || headers_here;
            if done.is_empty() && group <= free && (need <= free || fresh) {
                self.put_rows(&table, row..end, &mut shown, path);
                (row, headers_here) = (end, false);
                continue;
            }
            // Vertical merges do not tie their rows to one column: those that fit stay here.
            if done.is_empty() && end > row + 1 && group > free && row >= table.header_rows {
                let mut height = Length::ZERO;
                let fitting = table.rows.iter().take(end).skip(row).take_while(|r| {
                    height += r.height;
                    height <= free
                });
                let count = fitting.count().max(usize::from(fresh));
                if count > 0 {
                    self.put_rows(&table, row..row + count, &mut shown, path);
                    (row, headers_here) = (row + count, false);
                    continue;
                }
            }
            let splittable = end == row + 1 && !current.cant_split && !current.exact && row >= table.header_rows;
            // A row taller than a column is cut even when it asks not to be.
            let tall = current.height > self.st.bottom - self.st.top && !current.exact;
            if (splittable || tall && fresh)
                && let Some(cuts) = cut(current, &done, free)
            {
                let complete = cuts.iter().zip(&current.cells).all(|(c, cell)| c.end >= cell.units.len());
                done = cuts.iter().map(|c| c.end).collect();
                self.put_row(&table, row, Some(&cuts), path);
                headers_here = false;
                if complete {
                    row += 1;
                    done.clear();
                    continue;
                }
            } else if fresh {
                // Nothing to gain by moving on: show it, overflowing.
                let cuts = (!done.is_empty()).then(|| rest(current, &done));
                for r in row..end {
                    self.put_row(&table, r, cuts.as_deref(), path);
                }
                shown.clear();
                (row, headers_here) = (end, false);
                done.clear();
                continue;
            }
            self.cursor = None;
            self.next_column();
            headers_here = false;
            if row >= table.header_rows && table.header_height() < (self.st.bottom - self.st.top) / 2 {
                for r in 0..table.header_rows {
                    self.put_row(&table, r, None, path);
                    headers_here = true;
                }
            }
        }
        self.st.y += table.space.1;
        self.st.previous = None;
    }

    /// Places whole rows, showing of each merged cell the part they cover.
    fn put_rows(&mut self, table: &Arc<TableBox>, rows: Range<usize>, shown: &mut Shown, path: &[Step]) {
        let slice = merged::slice(table, rows.start, rows.end, shown);
        for row in rows {
            self.put_row(&slice, row, None, path);
        }
    }

    fn put_row(&mut self, table: &Arc<TableBox>, index: usize, cuts: Option<&[Range<usize>]>, path: &[Step]) {
        let Some(row) = table.rows.get(index) else { return };
        let column = self.column();
        let full = place::full_row(table, index);
        let cuts = cuts.unwrap_or(&full);
        let whole = cuts.iter().zip(&full).all(|(a, b)| a == b);
        let height =
            if whole { row.height } else { row.cells.iter().zip(cuts).map(|(c, cut)| place::cut_height(c, cut)).max().unwrap_or_default() };
        let notes: Vec<_> = row
            .cells
            .iter()
            .zip(cuts)
            .flat_map(|(c, cut)| c.units.get(cut.clone()).unwrap_or_default())
            .filter_map(|u| match &u.kind {
                UnitKind::Line { para, line } => para.lines.get(*line),
                UnitKind::Row { .. } => None,
            })
            .flat_map(|l| l.notes.iter().copied())
            .collect();
        let area = Rect::new(column.0, self.st.y, column.1, height);
        let context = self.context();
        let target = Target { story: Story::Body, path, area, page: context };
        let origin = Point::new(column.0, self.st.y);
        place::row(self.m, &mut self.st.page.items, table, index, cuts, origin, height, &target);
        self.st.y += height;
        self.st.overhang = Length::ZERO;
        self.st.empty = false;
        self.add_notes(&notes);
    }
}

/// End of the rows tied to `row` by vertical merges.
fn group_end(table: &TableBox, row: usize) -> usize {
    let joined = table.rows.iter().skip(row).take_while(|r| r.joined).count();
    (row + joined + 1).min(table.rows.len())
}

fn rest(row: &RowBox, done: &[usize]) -> Vec<Range<usize>> {
    row.cells.iter().enumerate().map(|(i, c)| done.get(i).copied().unwrap_or(0)..c.units.len()).collect()
}

/// The units of each cell that fit in `free`; `None` when some cell could show nothing of what it has left.
fn cut(row: &RowBox, done: &[usize], free: Length) -> Option<Vec<Range<usize>>> {
    let mut any = false;
    let mut out = Vec::with_capacity(row.cells.len());
    for (cell, left) in row.cells.iter().zip(rest(row, done)) {
        let mut end = left.start;
        // The bottom border of the last row may hang half a point under the body, as in LibreOffice.
        while end < left.end && place::cut_height(cell, &(left.start..end + 1)) <= free + Length::pt(0.5) {
            end += 1;
        }
        if end == left.start && !left.is_empty() {
            return None;
        }
        any |= end > left.start;
        out.push(left.start..end);
    }
    any.then_some(out)
}
