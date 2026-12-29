//! Tables.

use super::Writer;
use super::paragraph::Place;
use super::prepare::Spans;
use crate::common::borders;
use crate::common::units::{length, percent};
use crate::common::xml::Element;
use crate::text::names;
use rt_core::Length;
use rt_document::{Alignment, Borders, Cell, CellMerge, CellVertical, Row, StyleKind, Table, TableProps, TableWidth};

/// `grid` is the sum of the columns, the width of a table that follows them.
pub(super) fn properties(p: &TableProps, grid: Length) -> Element {
    let fills = p.width == TableWidth::Relative(1.0);
    let align = match p.alignment {
        Some(Alignment::Start) => "left",
        Some(Alignment::Center) => "center",
        Some(Alignment::End) => "right",
        _ if fills => "margins",
        _ => "left",
    };
    let mut e = Element::new("style:table-properties").with("table:align", align);
    // Other programs would stretch a table aligned on the margins.
    if align == "left" && p.alignment != Some(Alignment::Start) {
        e.set("rt:align", "none")
    }
    match p.width {
        TableWidth::Fixed(w) => e.set("style:width", length(w)),
        TableWidth::Relative(_) if fills && align == "margins" => {}
        TableWidth::Relative(share) => e.set("style:rel-width", percent(share)),
        TableWidth::Auto if grid > Length::ZERO => {
            e.set("style:width", length(grid));
            e.set("rt:width", "auto")
        }
        TableWidth::Auto => e.set("rt:width", "auto"),
    }
    if p.indent != Length::ZERO {
        e.set("fo:margin-left", length(p.indent))
    }
    e.set("table:border-model", if p.spacing == Length::ZERO { "collapsing" } else { "separating" });
    if p.spacing != Length::ZERO {
        e.set("rt:spacing", length(p.spacing))
    }
    if p.autofit {
        e.set("rt:autofit", "true")
    }
    if p.right_to_left {
        e.set("style:writing-mode", "rl-tb")
    }
    e
}

/// Borders of a cell: its own, else those the table draws on its edges and inside.
fn outline(table: &Borders, cell: &Borders, top: bool, bottom: bool, first: bool, last: bool) -> Borders {
    Borders {
        top: cell.top.or(if top { table.top } else { table.inside_horizontal }),
        bottom: cell.bottom.or(if bottom { table.bottom } else { table.inside_horizontal }),
        start: cell.start.or(if first { table.start } else { table.inside_vertical }),
        end: cell.end.or(if last { table.end } else { table.inside_vertical }),
        ..Borders::default()
    }
}

/// Rows covered by the merge beginning at `column` of the first row of `rows`.
fn merged_rows(rows: &[Row], column: usize) -> usize {
    let continues = |row: &Row| {
        let mut at = 0;
        row.cells.iter().any(|c| {
            let here = at == column && c.merge == CellMerge::Continue;
            at += usize::from(c.span.max(1));
            here
        })
    };
    1 + rows.iter().skip(1).take_while(|r| continues(r)).count()
}

impl Writer<'_> {
    fn style(&mut self, prefix: &'static str, family: &str, properties: Element) -> String {
        let mut style = Element::new("style:style").with("style:family", family);
        style.push(properties);
        self.auto.intern(prefix, style)
    }

    pub(super) fn table(&mut self, t: &Table, spans: &Spans, place: &Place) -> Element {
        self.tables += 1;
        let mut e = Element::new("table:table").with("table:name", format!("Table{}", self.tables));
        let mut p = properties(&t.props, t.grid.iter().copied().sum());
        borders::write_shading(&mut p, t.props.shading);
        let room = self.doc.meta.custom.get(&format!("rt:table-space:{}", t.id.0)).and_then(|v| v.split_once(' '));
        if let Some((above, below)) = room {
            for (side, value) in [("fo:margin-top", above), ("fo:margin-bottom", below)] {
                if let Ok(value) = value.parse() {
                    p.set(side, length(Length(value)))
                }
            }
        }
        let mut style = Element::new("style:style").with("style:family", "table");
        if let Some((master, number)) = &place.master {
            style.set("style:master-page-name", master.clone());
            if let Some(n) = number {
                p.set("style:page-number", n.to_string())
            }
        }
        style.push(p);
        e.set("table:style-name", self.auto.intern("Ta", style));
        if let Some(id) = &t.style {
            let name = self.style_name(id, StyleKind::Table).unwrap_or_else(|| names::encode(&id.0));
            e.set("table:template-name", name)
        }
        for width in &t.grid {
            let p = Element::new("style:table-column-properties").with("style:column-width", length(*width));
            let name = self.style("co", "table-column", p);
            e.push(Element::new("table:table-column").with("table:style-name", name))
        }
        let header = t.rows.iter().take_while(|r| r.header).count();
        let mut headers = Element::new("table:table-header-rows");
        for (i, row) in t.rows.iter().enumerate() {
            let written = self.row(t, i, row, spans);
            if i < header {
                headers.push(written)
            } else {
                e.push(written)
            }
            if i + 1 == header {
                e.push(std::mem::take(&mut headers))
            }
        }
        e
    }

    fn row(&mut self, t: &Table, index: usize, row: &Row, spans: &Spans) -> Element {
        let mut p = Element::new("style:table-row-properties");
        if let Some(h) = row.height {
            p.set(if row.exact { "style:row-height" } else { "style:min-row-height" }, length(h))
        }
        if row.cant_split {
            p.set("fo:keep-together", "always")
        }
        let mut e = Element::new("table:table-row");
        if !p.is_bare() {
            e.set("table:style-name", self.style("ro", "table-row", p))
        }
        let mut column = 0;
        for (n, cell) in row.cells.iter().enumerate() {
            let width = usize::from(cell.span.max(1));
            let covered = cell.merge == CellMerge::Continue;
            let mut c = Element::new(if covered { "table:covered-table-cell" } else { "table:table-cell" });
            let edges = (index == 0, index + 1 == t.rows.len(), n == 0, n + 1 == row.cells.len());
            let outline = outline(&t.props.borders, &cell.borders, edges.0, edges.1, edges.2, edges.3);
            if let Some(name) = self.cell_style(t, cell, outline) {
                c.set("table:style-name", name)
            }
            if !covered && width > 1 {
                c.set("table:number-columns-spanned", width.to_string())
            }
            if cell.merge == CellMerge::Start {
                let rows = merged_rows(t.rows.get(index..).unwrap_or_default(), column);
                c.set("table:number-rows-spanned", rows.to_string());
                if width == 1 {
                    c.set("table:number-columns-spanned", "1")
                }
            }
            c.set("office:value-type", "string");
            self.cell_blocks(&cell.blocks, spans, &mut c);
            e.push(c);
            for _ in 1..width.min(1000) {
                e.push(Element::new("table:covered-table-cell"))
            }
            column += width;
        }
        e
    }

    fn cell_style(&mut self, t: &Table, cell: &Cell, b: Borders) -> Option<String> {
        let mut p = Element::new("style:table-cell-properties");
        if b != Borders::default() {
            for (side, border) in borders::SIDES.into_iter().zip([b.top, b.end, b.bottom, b.start]) {
                borders::write(&mut p, side, border)
            }
        }
        if let Some(s) = cell.shading {
            borders::write_shading(&mut p, s)
        }
        // A cell has one padding per side, which its borders are read with.
        p.attrs.retain(|(key, _)| !key.starts_with("fo:padding"));
        let padding = cell.padding.or(t.props.padding);
        for (side, border) in borders::SIDES.into_iter().zip([b.top, b.end, b.bottom, b.start]) {
            let inner = padding.map(|i| match side {
                "top" => i.top,
                "right" => i.right,
                "bottom" => i.bottom,
                _ => i.left,
            });
            if let Some(v) = inner {
                p.set(&format!("fo:padding-{side}"), length(v))
            }
            if let Some(x) = border.filter(|x| x.padding != inner.unwrap_or_default()) {
                borders::exact(&mut p, side, x)
            }
        }
        match cell.vertical {
            CellVertical::Top => {}
            CellVertical::Center => p.set("style:vertical-align", "middle"),
            CellVertical::Bottom => p.set("style:vertical-align", "bottom"),
        }
        (!p.is_bare()).then(|| self.style("ce", "table-cell", p))
    }
}
