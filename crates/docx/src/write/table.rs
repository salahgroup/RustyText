//! `w:tbl`.

use super::Writer;
use super::props::{border, borders, flag, shading, val};
use crate::names::{CELL_VERTICAL, name};
use crate::xml::Element;
use rt_core::{Insets, Length, Result};
use rt_document::{Alignment, Border, Borders, Cell, CellMerge, CellVertical, Row, Shading, Table, TableProps, TableWidth};

const SIDES: [&str; 6] = ["w:top", "w:left", "w:bottom", "w:right", "w:insideH", "w:insideV"];

fn width(element: &str, kind: &str, value: i64) -> Element {
    Element::new(element).with("w:w", value).with("w:type", kind)
}

fn margins(element: &str, m: &Insets) -> Element {
    let mut e = Element::new(element);
    for (side, value) in [("w:top", m.top), ("w:left", m.left), ("w:bottom", m.bottom), ("w:right", m.right)] {
        e.push(width(side, "dxa", value.to_twips()));
    }
    e
}

/// The children of `w:tblPr` that follow the style reference, in schema order.
/// `margin` is added to the indent for the files where it places the text rather than the edge.
fn properties(props: &TableProps, margin: Option<Length>) -> Vec<Element> {
    let mut out = Vec::new();
    if props.right_to_left {
        out.push(Element::new("w:bidiVisual"));
    }
    out.push(match props.width {
        TableWidth::Auto => width("w:tblW", "auto", 0),
        TableWidth::Fixed(w) => width("w:tblW", "dxa", w.to_twips()),
        TableWidth::Relative(share) => width("w:tblW", "pct", (share * 5000.0).round() as i64),
    });
    if let Some(a) = props.alignment {
        out.push(val(
            "w:jc",
            match a {
                Alignment::Center => "center",
                Alignment::End => "right",
                _ => "left",
            },
        ));
    }
    if props.spacing != Length::ZERO {
        out.push(width("w:tblCellSpacing", "dxa", props.spacing.to_twips()));
    }
    if props.indent != Length::ZERO {
        let indent = props.indent + margin.unwrap_or(Length::ZERO);
        out.push(width("w:tblInd", "dxa", indent.to_twips()));
    }
    if props.borders != Borders::default() {
        out.push(borders("w:tblBorders", &props.borders, SIDES));
    }
    if props.shading != Shading::default() {
        out.push(shading(&props.shading));
    }
    if !props.autofit {
        out.push(Element::new("w:tblLayout").with("w:type", "fixed"));
    }
    if let Some(padding) = &props.padding {
        out.push(margins("w:tblCellMar", padding));
    }
    out
}

pub(super) fn table_style_properties(props: &TableProps) -> Element {
    let mut e = Element::new("w:tblPr");
    // A style has no width or direction of its own.
    properties(props, None).into_iter().filter(|c| c.name != "w:tblW" && c.name != "w:bidiVisual").for_each(|c| e.push(c));
    e
}

/// Conditional formats are already on the cells, so the style must not add them again.
fn look_off() -> Element {
    let mut e = val("w:tblLook", "0600");
    for (key, value) in [("w:firstRow", 0), ("w:lastRow", 0), ("w:firstColumn", 0), ("w:lastColumn", 0), ("w:noHBand", 1), ("w:noVBand", 1)]
    {
        e = e.with(key, value);
    }
    e
}

fn row_properties(row: &Row) -> Element {
    let mut e = Element::new("w:trPr");
    if row.cant_split {
        e.push(flag("w:cantSplit", true));
    }
    if let Some(height) = row.height {
        e.push(val("w:trHeight", height.to_twips()).with("w:hRule", if row.exact { "exact" } else { "atLeast" }));
    }
    if row.header {
        e.push(flag("w:tblHeader", true));
    }
    e
}

fn cell_borders(b: &Borders) -> Element {
    let side = |name, value: Option<Border>| value.map(|v| border(name, &v));
    let mut e = Element::new("w:tcBorders");
    let sides = [side("w:top", b.top), side("w:left", b.start), side("w:bottom", b.bottom), side("w:right", b.end)];
    let inner = [side("w:insideH", b.inside_horizontal), side("w:insideV", b.inside_vertical)];
    sides.into_iter().chain(inner).flatten().for_each(|c| e.push(c));
    e
}

impl Writer<'_> {
    fn cell(&mut self, cell: &Cell, grid: &[Length]) -> Result<Element> {
        let mut pr = Element::new("w:tcPr");
        let span = usize::from(cell.span.max(1));
        pr.push(width("w:tcW", "dxa", grid.iter().take(span).copied().sum::<Length>().to_twips()));
        if span > 1 {
            pr.push(val("w:gridSpan", span));
        }
        match cell.merge {
            CellMerge::None => {}
            CellMerge::Start => pr.push(val("w:vMerge", "restart")),
            CellMerge::Continue => pr.push(Element::new("w:vMerge")),
        }
        pr.push_used(cell_borders(&cell.borders));
        if let Some(s) = &cell.shading {
            pr.push(shading(s));
        }
        if let Some(padding) = &cell.padding {
            pr.push(margins("w:tcMar", padding));
        }
        if cell.vertical != CellVertical::Top {
            pr.push(val("w:vAlign", name(CELL_VERTICAL, &cell.vertical).unwrap_or("top")));
        }
        let mut e = Element::new("w:tc").child_el(pr);
        let blocks = self.blocks(&cell.blocks, None)?;
        let needs_paragraph = blocks.last().is_none_or(|b| b.name == "w:tbl");
        blocks.into_iter().for_each(|b| e.push(b));
        if needs_paragraph {
            e.push(Element::new("w:p"));
        }
        Ok(e)
    }

    pub(super) fn table(&mut self, table: &Table) -> Result<Element> {
        let mut pr = Element::new("w:tblPr");
        let styles = &self.document.styles.styles;
        if let Some(style) = table.style.as_ref().filter(|s| styles.contains_key(*s)) {
            pr.push(val("w:tblStyle", &style.0));
        }
        if let Some(position) = &table.position {
            pr.push(crate::position::write(position));
        }
        let props = &table.props;
        let from_left = matches!(props.alignment, None | Some(Alignment::Start));
        let old = self.document.settings.compatibility < 15 && from_left && props.indent != Length::ZERO;
        properties(props, old.then(|| crate::values::leading_margin(table))).into_iter().for_each(|c| pr.push(c));
        pr.push(look_off());
        let mut grid = Element::new("w:tblGrid");
        table.grid.iter().for_each(|w| grid.push(Element::new("w:gridCol").with("w:w", w.to_twips().max(0))));
        let mut e = Element::new("w:tbl").child_el(pr).child_el(grid);
        for row in &table.rows {
            let mut tr = Element::new("w:tr");
            let mut properties = row_properties(row);
            // Last in the schema order.
            properties.children.extend(row.revision.as_ref().map(|r| crate::xml::Node::Element(self.tracked(r))));
            tr.push_used(properties);
            let mut column = 0;
            for cell in &row.cells {
                let widths = table.grid.get(column..).unwrap_or_default();
                tr.push(self.cell(cell, widths)?);
                column += usize::from(cell.span.max(1));
            }
            e.push(tr);
        }
        Ok(e)
    }
}
