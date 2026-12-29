//! `w:tbl`: grid, rows, cells and merges.

use super::body::close_container;
use super::inline::tracked;
use super::props::{borders, shading};
use super::{Reader, alternate, tablestyle};
use crate::drawingml::Theme;
use crate::values::{int, on, share, twips};
use crate::xml::Element;
use rt_core::{Error, Insets, Length, NodeId, Result};
use rt_document::{Alignment, Border, BorderStyle, Borders, Cell, CellMerge, CellVertical, Row, Table, TableProps, TableWidth};

const MAX_COLUMNS: usize = 1000;
const MAX_DEPTH: usize = 24;
const MAX_CELLS: usize = 200_000;

pub(super) fn margins(e: &Element, start: Insets) -> Insets {
    let side = |names: [&str; 2], old| names.iter().find_map(|n| e.child(n)).and_then(|s| s.attr("w:w")).and_then(twips).unwrap_or(old);
    Insets {
        top: side(["w:top", "w:top"], start.top),
        right: side(["w:end", "w:right"], start.right),
        bottom: side(["w:bottom", "w:bottom"], start.bottom),
        left: side(["w:start", "w:left"], start.left),
    }
}

fn width(e: &Element) -> TableWidth {
    let value = e.attr("w:w").unwrap_or("0");
    match e.attr("w:type") {
        Some("dxa") | None => twips(value).filter(|w| w.0 > 0).map_or(TableWidth::Auto, TableWidth::Fixed),
        Some("pct") => share(value, 5000.0).filter(|w| *w > 0.0).map_or(TableWidth::Auto, TableWidth::Relative),
        _ => TableWidth::Auto,
    }
}

/// Applies a `w:tblPr` over what is already set, so that styles can be layered.
pub(super) fn table_props(tbl: &Element, theme: &Theme, props: &mut TableProps) {
    for e in tbl.elements() {
        match e.name.as_str() {
            "w:tblW" => props.width = width(e),
            "w:jc" => {
                props.alignment = e.val().map(|v| match v {
                    "center" => Alignment::Center,
                    "right" | "end" => Alignment::End,
                    _ => Alignment::Start,
                })
            }
            "w:tblInd" => props.indent = e.attr("w:w").and_then(twips).unwrap_or(Length::ZERO),
            "w:tblBorders" => {
                let new = borders(e, theme);
                let old = &mut props.borders;
                old.top = new.top.or(old.top);
                old.end = new.end.or(old.end);
                old.bottom = new.bottom.or(old.bottom);
                old.start = new.start.or(old.start);
                old.inside_horizontal = new.inside_horizontal.or(old.inside_horizontal);
                old.inside_vertical = new.inside_vertical.or(old.inside_vertical);
            }
            "w:shd" => props.shading = shading(e, theme),
            "w:tblCellMar" => {
                // Word's own default when a table says nothing about a side.
                let side = Length::twips(108);
                let default = Insets { top: Length::ZERO, right: side, bottom: Length::ZERO, left: side };
                props.padding = Some(margins(e, props.padding.unwrap_or(default)));
            }
            "w:tblCellSpacing" => props.spacing = e.attr("w:w").and_then(twips).unwrap_or(Length::ZERO),
            "w:tblLayout" => props.autofit = e.attr("w:type") != Some("fixed"),
            "w:bidiVisual" => props.right_to_left = on(e.val()),
            _ => {}
        }
    }
}

/// Rows or cells, looking through the wrappers that may surround them.
fn members<'a>(parent: &'a Element, name: &str, out: &mut Vec<&'a Element>) {
    for e in parent.elements() {
        match e.name.as_str() {
            n if n == name => out.push(e),
            "w:sdt" => e.child("w:sdtContent").into_iter().for_each(|c| members(c, name, out)),
            "w:customXml" | "w:ins" | "w:del" | "w:moveFrom" | "w:moveTo" => members(e, name, out),
            "mc:AlternateContent" => alternate(e).into_iter().for_each(|c| members(c, name, out)),
            _ => {}
        }
    }
}

/// An invisible cell standing for the grid columns a row skips.
fn filler(span: i64) -> Cell {
    let none = Some(Border { style: BorderStyle::None, width: Length::ZERO, color: None, padding: Length::ZERO });
    let borders = Borders { top: none, start: none, bottom: none, end: none, ..Borders::default() };
    Cell { span: span.clamp(1, MAX_COLUMNS as i64) as u16, borders, ..Cell::default() }
}

impl Reader<'_> {
    fn cell(&mut self, e: &Element) -> Result<(Cell, bool)> {
        let mut cell = Cell { id: NodeId::new(), ..Cell::default() };
        let mut horizontal_continue = false;
        for p in e.child("w:tcPr").into_iter().flat_map(Element::elements) {
            match p.name.as_str() {
                "w:gridSpan" => cell.span = p.val().and_then(int).map_or(1, |v| v.clamp(1, MAX_COLUMNS as i64) as u16),
                "w:vMerge" => cell.merge = if p.val() == Some("restart") { CellMerge::Start } else { CellMerge::Continue },
                "w:hMerge" => horizontal_continue = p.val() != Some("restart"),
                "w:tcBorders" => cell.borders = borders(p, &self.theme),
                "w:shd" => cell.shading = Some(shading(p, &self.theme)),
                "w:tcMar" => cell.padding = Some(margins(p, Insets::default())),
                "w:vAlign" => {
                    cell.vertical = p.val().and_then(|v| crate::names::variant(crate::names::CELL_VERTICAL, v)).unwrap_or(CellVertical::Top)
                }
                _ => {}
            }
        }
        cell.blocks = self.container(e)?;
        Ok((cell, horizontal_continue))
    }

    fn row(&mut self, e: &Element) -> Result<Row> {
        let mut row = Row::default();
        let (mut before, mut after) = (0, 0);
        for p in e.child("w:trPr").into_iter().flat_map(Element::elements) {
            match p.name.as_str() {
                "w:trHeight" => {
                    row.height = p.val().and_then(twips).filter(|h| h.0 > 0);
                    row.exact = p.attr("w:hRule") == Some("exact");
                }
                "w:tblHeader" => row.header = on(p.val()),
                "w:cantSplit" => row.cant_split = on(p.val()),
                "w:gridBefore" => before = p.val().and_then(int).unwrap_or(0),
                "w:gridAfter" => after = p.val().and_then(int).unwrap_or(0),
                "w:ins" | "w:del" => row.revision = tracked(e.child("w:trPr").unwrap_or(e)),
                _ => {}
            }
        }
        if before > 0 {
            row.cells.push(filler(before));
        }
        let mut cells = Vec::new();
        members(e, "w:tc", &mut cells);
        for tc in cells.into_iter().take(MAX_COLUMNS) {
            self.budget.0 = self.budget.0.checked_sub(1).ok_or_else(|| Error::TooLarge("too many table cells".into()))?;
            let (cell, merged) = self.cell(tc)?;
            match row.cells.last_mut() {
                Some(previous) if merged => previous.span = previous.span.saturating_add(cell.span),
                _ => row.cells.push(cell),
            }
        }
        if after > 0 {
            row.cells.push(filler(after));
        }
        if row.cells.is_empty() {
            row.cells.push(Cell::default());
        }
        Ok(row)
    }

    /// Whether a table placed from the left says where, itself or through its style.
    fn states_indent(&self, table: &Table, properties: Option<&Element>) -> bool {
        let states = |p: Option<&Element>| p.is_some_and(|p| p.child("w:tblInd").is_some());
        let from_left = matches!(table.props.alignment, None | Some(Alignment::Start));
        let style = self.styles.table_chain(table.style.as_ref());
        from_left && (states(properties) || style.iter().any(|s| states(s.child("w:tblPr"))))
    }

    /// `None` for a table without a row.
    pub(super) fn table(&mut self, e: &Element) -> Result<Option<Table>> {
        if self.depth >= MAX_DEPTH {
            return Err(Error::TooLarge("tables nested too deeply".into()));
        }
        let mut table =
            Table { id: NodeId::new(), style: None, props: TableProps::default(), grid: Vec::new(), rows: Vec::new(), position: None };
        let properties = e.child("w:tblPr");
        let style = properties.and_then(|p| p.child_val("w:tblStyle")).map(|s| self.styles.id(s));
        table.style = style.clone().or_else(|| self.styles.default_table.clone());
        table.props = table.style.as_ref().and_then(|s| self.styles.sheet.styles.get(s)?.table.clone()).unwrap_or_default();
        table.props.autofit = true;
        if let Some(p) = properties {
            table_props(p, &self.theme, &mut table.props);
            table.position = p.child("w:tblpPr").map(crate::position::read);
        }
        let columns = e.child("w:tblGrid").into_iter().flat_map(Element::elements).filter(|c| c.name == "w:gridCol");
        table.grid = columns.take(MAX_COLUMNS).map(|c| c.attr("w:w").and_then(twips).unwrap_or(Length::ZERO)).collect();
        let mut rows = Vec::new();
        members(e, "w:tr", &mut rows);
        self.depth += 1;
        let read: Result<Vec<Row>> = rows.into_iter().take(MAX_CELLS).map(|r| self.row(r)).collect();
        self.depth -= 1;
        table.rows = read?;
        if table.rows.is_empty() {
            return Ok(None);
        }
        let columns = table.rows.iter().map(|r| r.cells.iter().map(|c| usize::from(c.span)).sum()).max().unwrap_or(1);
        table.grid.resize(columns.clamp(table.grid.len(), MAX_COLUMNS.max(table.grid.len())), Length::twips(1417));
        for row in &mut table.rows {
            row.cells.iter_mut().for_each(|c| close_container(&mut c.blocks));
        }
        tablestyle::apply(&mut table, properties, &self.styles, &self.theme);
        if self.compatibility < 15 && self.states_indent(&table, properties) {
            table.props.indent -= crate::values::leading_margin(&table);
        }
        Ok(Some(table))
    }
}
