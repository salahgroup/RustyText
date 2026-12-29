//! Table rows: the description of the cells, then their content.

use super::{Place, Writer, twips};
use rt_document::{Cell, CellMerge, CellVertical, Row, Table};
use std::fmt::Write;

impl<'a> Writer<'a> {
    pub(super) fn table(&mut self, table: &'a Table, depth: usize) {
        for (r, row) in table.rows.iter().enumerate() {
            let nested = depth > 1;
            if !nested {
                self.row_description(table, r, row);
            }
            for cell in &row.cells {
                let blocks: Vec<_> = if cell.merge == CellMerge::Continue { Vec::new() } else { cell.blocks.iter().collect() };
                self.blocks(&blocks, Place { depth }, true);
                self.out.push_str(if nested { "\\nestcell{\\nonesttables\\par}\n" } else { "\\cell\n" });
            }
            if nested {
                self.in_table(depth, "\\pard\\plain");
                self.out.push_str("{\\*\\nesttableprops");
                self.row_description(table, r, row);
                self.out.push_str("\\nestrow}{\\nonesttables\\par}\n");
            } else {
                // Word wants the description again before the end of the row.
                self.in_table(depth, "\\pard\\plain");
                self.row_description(table, r, row);
                self.out.push_str("\\row\n");
            }
        }
        self.out.push_str("\\pard\\plain\n");
    }

    fn row_description(&mut self, table: &Table, r: usize, row: &Row) {
        let left = twips(table.props.indent);
        let _ = write!(self.out, "\\trowd\\trgaph108\\trleft{left}");
        if row.header {
            self.out.push_str("\\trhdr");
        }
        if row.cant_split {
            self.out.push_str("\\trkeep");
        }
        if let Some(height) = row.height {
            let sign = if row.exact { -1 } else { 1 };
            let _ = write!(self.out, "\\trrh{}", sign * twips(height));
        }
        let mut column = 0;
        let mut right = left;
        for cell in &row.cells {
            let next = column + usize::from(cell.span);
            let width: i64 = table.grid.iter().skip(column).take(cell.span.into()).map(|&w| twips(w)).sum();
            right += width.max(1);
            let edges = [r == 0, r + 1 == table.rows.len(), column == 0, next >= table.grid.len()];
            self.cell_description(table, cell, edges);
            let _ = write!(self.out, "\\cellx{right}");
            column = next;
        }
        self.out.push('\n');
    }

    /// `edges` tells whether the cell touches the top, bottom, start and end of the table.
    fn cell_description(&mut self, table: &Table, cell: &Cell, edges: [bool; 4]) {
        match cell.merge {
            CellMerge::None => {}
            CellMerge::Start => self.out.push_str("\\clvmgf"),
            CellMerge::Continue => self.out.push_str("\\clvmrg"),
        }
        match cell.vertical {
            CellVertical::Top => {}
            CellVertical::Center => self.out.push_str("\\clvertalc"),
            CellVertical::Bottom => self.out.push_str("\\clvertalb"),
        }
        let outer = &table.props.borders;
        let inside = [outer.inside_horizontal, outer.inside_horizontal, outer.inside_vertical, outer.inside_vertical];
        let sides = [
            ("clbrdrt", cell.borders.top, outer.top),
            ("clbrdrb", cell.borders.bottom, outer.bottom),
            ("clbrdrl", cell.borders.start, outer.start),
            ("clbrdrr", cell.borders.end, outer.end),
        ];
        for (((word, own, outside), inside), edge) in sides.into_iter().zip(inside).zip(edges) {
            self.border(word, own.or(if edge { outside } else { inside }));
        }
        if let Some(fill) = cell.shading.and_then(|s| s.fill).or(table.props.shading.fill) {
            let n = self.color(fill);
            let _ = write!(self.out, "\\clcbpat{n}");
        }
    }
}
