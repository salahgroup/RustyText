//! Conditional formatting of table styles (first row, bands, corners), turned into direct formatting.

use super::props::{borders, char_props, para_props, shading};
use super::styles::Styles;
use crate::drawingml::Theme;
use crate::values::{int, on};
use crate::xml::Element;
use rt_document::{Block, Borders, Cell, CharProps, ParaProps, Table};
use std::sync::Arc;

/// Which conditions `w:tblLook` turns on.
#[derive(Clone, Copy)]
struct Look {
    first_row: bool,
    last_row: bool,
    first_column: bool,
    last_column: bool,
    rows_banded: bool,
    columns_banded: bool,
}

fn look(properties: Option<&Element>) -> Look {
    let e = properties.and_then(|p| p.child("w:tblLook"));
    let bits = e.and_then(Element::val).and_then(|v| u32::from_str_radix(v, 16).ok()).unwrap_or(0x04A0);
    let flag = |name: &str, bit: u32| e.and_then(|e| e.attr(name)).map_or(bits & bit != 0, |v| on(Some(v)));
    Look {
        first_row: flag("w:firstRow", 0x20),
        last_row: flag("w:lastRow", 0x40),
        first_column: flag("w:firstColumn", 0x80),
        last_column: flag("w:lastColumn", 0x100),
        rows_banded: !flag("w:noHBand", 0x200),
        columns_banded: !flag("w:noVBand", 0x400),
    }
}

/// Condition names that apply to a cell, weakest first.
fn conditions(look: Look, row: (usize, usize), column: (usize, usize), band: (usize, usize)) -> Vec<&'static str> {
    let first_row = look.first_row && row.0 == 0;
    let last_row = look.last_row && row.0 + 1 == row.1;
    let first_column = look.first_column && column.0 == 0;
    let last_column = look.last_column && column.0 + 1 == column.1;
    let mut out = vec!["wholeTable"];
    if look.columns_banded && !first_column && !last_column {
        let index = column.0 - usize::from(look.first_column);
        out.push(if (index / band.1) % 2 == 0 { "band1Vert" } else { "band2Vert" });
    }
    if look.rows_banded && !first_row && !last_row {
        let index = row.0 - usize::from(look.first_row);
        out.push(if (index / band.0) % 2 == 0 { "band1Horz" } else { "band2Horz" });
    }
    for (applies, name) in [
        (first_column, "firstCol"),
        (last_column, "lastCol"),
        (first_row, "firstRow"),
        (last_row, "lastRow"),
        (first_row && first_column, "nwCell"),
        (first_row && last_column, "neCell"),
        (last_row && first_column, "swCell"),
        (last_row && last_column, "seCell"),
    ] {
        if applies {
            out.push(name);
        }
    }
    out
}

/// The formatting a table style gives one cell.
#[derive(Default)]
struct CellStyle {
    char: CharProps,
    para: ParaProps,
    borders: Borders,
    shading: Option<rt_document::Shading>,
}

impl CellStyle {
    /// `edges` tells whether the cell is first and last in its row.
    fn add(&mut self, source: &Element, theme: &Theme, edges: (bool, bool), region: &str) {
        if let Some(r) = source.child("w:rPr") {
            self.char.apply(&char_props(r, theme).0);
        }
        if let Some(p) = source.child("w:pPr") {
            self.para.apply(&para_props(p, theme));
        }
        let Some(tc) = source.child("w:tcPr") else { return };
        if let Some(s) = tc.child("w:shd") {
            self.shading = Some(shading(s, theme));
        }
        // Borders of the whole table are already in the table properties.
        let Some(b) = tc.child("w:tcBorders").filter(|_| region != "wholeTable") else { return };
        let new = borders(b, theme);
        let start = if edges.0 { new.start } else { new.inside_vertical.or(new.start) };
        let end = if edges.1 { new.end } else { new.inside_vertical.or(new.end) };
        let old = &mut self.borders;
        old.top = new.top.or(old.top);
        old.bottom = new.bottom.or(old.bottom);
        old.start = start.or(old.start);
        old.end = end.or(old.end);
    }
}

macro_rules! fill {
    ($target:expr, $from:expr, $unless:expr; $($field:ident),*) => {
        $(if $target.$field.is_none() && $unless.$field.is_none() { $target.$field.clone_from(&$from.$field) })*
    };
}

/// Gives the paragraphs of a cell what neither they nor their styles set.
fn format_text(cell: &mut Cell, style: &CellStyle, styles: &Styles) {
    for block in &mut cell.blocks {
        let Block::Paragraph(p) = Arc::make_mut(block) else { continue };
        let (mut para, mut char) = (ParaProps::default(), CharProps::default());
        for s in styles.sheet.chain(&p.style).iter().rev() {
            para.apply(&s.para);
            char.apply(&s.char);
        }
        fill!(p.props, style.para, para; alignment, indent_start, indent_end, indent_first, space_before, space_after, line_spacing);
        let paint = |props: &mut CharProps| {
            fill!(props, style.char, char; font, size, bold, italic, underline, color, all_caps, small_caps, strike);
        };
        paint(&mut p.mark);
        p.runs.iter_mut().for_each(|r| paint(&mut r.props));
        p.normalize();
    }
}

fn set_cell(cell: &mut Cell, style: &CellStyle, styles: &Styles) {
    let (own, new) = (&mut cell.borders, &style.borders);
    own.top = own.top.or(new.top);
    own.bottom = own.bottom.or(new.bottom);
    own.start = own.start.or(new.start);
    own.end = own.end.or(new.end);
    cell.shading = cell.shading.or(style.shading);
    if !style.char.is_empty() || !style.para.is_empty() {
        format_text(cell, style, styles);
    }
}

/// Resolves the style of `table` cell by cell.
pub(super) fn apply(table: &mut Table, properties: Option<&Element>, styles: &Styles, theme: &Theme) {
    let chain = styles.table_chain(table.style.as_ref());
    if chain.is_empty() {
        return;
    }
    let look = look(properties);
    let band = |name| {
        let size = chain.iter().rev().find_map(|s| s.child("w:tblPr")?.child_val(name).and_then(int));
        size.map_or(1, |v| v.clamp(1, 100) as usize)
    };
    let band = (band("w:tblStyleRowBandSize"), band("w:tblStyleColBandSize"));
    // Each condition once, with the sources of the whole style chain.
    let mut sources: Vec<(&str, Vec<&Element>)> = vec![("wholeTable", chain.clone())];
    for style in &chain {
        for part in style.elements().filter(|e| e.name == "w:tblStylePr").take(16) {
            let Some(kind) = part.attr("w:type") else { continue };
            match sources.iter_mut().find(|s| s.0 == kind) {
                Some(s) => s.1.push(part),
                None => sources.push((kind, vec![part])),
            }
        }
    }
    let rows = table.rows.len();
    for (r, row) in table.rows.iter_mut().enumerate() {
        let count = row.cells.len();
        for (c, cell) in row.cells.iter_mut().enumerate() {
            let mut style = CellStyle::default();
            for region in conditions(look, (r, rows), (c, count), band) {
                for source in sources.iter().filter(|s| s.0 == region).flat_map(|s| &s.1) {
                    style.add(source, theme, (c == 0, c + 1 == count), region);
                }
            }
            set_cell(cell, &style, styles);
        }
    }
}
