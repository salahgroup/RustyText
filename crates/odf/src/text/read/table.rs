//! Tables, with horizontal and vertical merges.

use super::page::relative;
use super::{MAX_CELLS, Reader, Sink};
use crate::common::borders;
use crate::common::units::parse_length;
use crate::common::xml::Element;
use rt_core::{Error, Insets, Length, NodeId, Result};
use rt_document::{Alignment, Block, Borders, Cell, CellMerge, CellVertical, Row, StyleId, StyleKind, Table, TableProps, TableWidth};

const MAX_COLUMNS: usize = 1000;

fn length(e: &Element, name: &str) -> Option<Length> {
    e.attr(name).and_then(parse_length)
}

fn repeat(e: &Element, name: &str) -> usize {
    e.attr(name).and_then(|v| v.parse().ok()).unwrap_or(1).clamp(1, MAX_CELLS)
}

fn insets(p: &Element) -> Option<Insets> {
    let side = |s: &str| length(p, &format!("fo:padding-{s}")).or_else(|| length(p, "fo:padding"));
    let values = ["top", "right", "bottom", "left"].map(side);
    values.iter().any(Option::is_some).then(|| {
        let [top, right, bottom, left] = values.map(Option::unwrap_or_default);
        Insets { top, right, bottom, left }
    })
}

fn margin(p: &Element, side: &str) -> Length {
    length(p, &format!("fo:margin-{side}")).or_else(|| length(p, "fo:margin")).unwrap_or_default()
}

pub(super) fn properties(p: &Element) -> TableProps {
    let align = p.attr("table:align").filter(|_| p.attr("rt:align").is_none());
    let given = match (p.attr("style:rel-width").and_then(relative), length(p, "style:width")) {
        (Some(share), _) => Some(TableWidth::Relative(share)),
        (None, Some(w)) => Some(TableWidth::Fixed(w)),
        (None, None) => None,
    };
    // As LibreOffice shows it: a table aligned on the margins, or without a width, fills the room.
    let width = match given {
        _ if p.attr("rt:width") == Some("auto") => TableWidth::Auto,
        Some(w) if !matches!(align, None | Some("margins")) || p.attr("rt:align").is_some() => w,
        _ => TableWidth::Relative(1.0),
    };
    TableProps {
        width,
        alignment: match align {
            Some("left") => Some(Alignment::Start),
            Some("center") => Some(Alignment::Center),
            Some("right") => Some(Alignment::End),
            _ => None,
        },
        indent: margin(p, "left"),
        spacing: length(p, "rt:spacing").unwrap_or_default(),
        autofit: p.attr("rt:autofit") == Some("true"),
        right_to_left: p.attr("style:writing-mode").is_some_and(|m| m.starts_with("rl")),
        ..TableProps::default()
    }
}

/// What is being collected while walking the rows.
#[derive(Default)]
struct Grid {
    widths: Vec<Length>,
    /// Share of each column, when the file gives one.
    shares: Vec<Option<f64>>,
    rows: Vec<Row>,
    /// Default cell style of each column.
    cell_styles: Vec<Option<String>>,
    /// For each column where a vertical merge goes on: rows left and columns covered.
    merges: Vec<(usize, u16)>,
    columns: usize,
}

/// Gives each column its width: from the shares when every column has one, which win over the widths.
fn distribute(grid: &mut Grid, total: Length) {
    let shares: Vec<f64> = grid.shares.iter().flatten().copied().collect();
    if shares.len() == grid.widths.len() {
        let sum: f64 = shares.iter().sum();
        // Widths that agree with the shares are kept, so that they do not drift by rounding.
        let written: Length = grid.widths.iter().copied().sum();
        let agree = grid.widths.iter().zip(&shares).all(|(w, s)| (*w - written.scale(s / sum)).abs() < Length::mm(0.2));
        if written == Length::ZERO || !agree {
            grid.widths = shares.iter().map(|s| total.scale(s / sum)).collect();
        }
        return;
    }
    let known: Length = grid.widths.iter().copied().sum();
    let unknown = grid.widths.iter().filter(|w| **w == Length::ZERO).count();
    if unknown > 0 {
        let count = i64::try_from(grid.widths.len().max(1)).unwrap_or(1);
        let each = if known < total { (total - known) / unknown as i64 } else { total / count };
        grid.widths.iter_mut().filter(|w| **w == Length::ZERO).for_each(|w| *w = each.max(Length::pt(1.0)));
    }
}

impl Reader<'_> {
    fn style_properties<'s>(&'s self, family: &str, name: Option<&str>, properties: &str) -> Option<&'s Element> {
        self.auto.get(&(family.into(), name?.into()))?.child(properties)
    }

    pub(super) fn table_into(&mut self, e: &Element, sink: &mut Sink) -> Result<()> {
        let style = e.attr("table:style-name").and_then(|n| self.auto.get(&("table".into(), n.into())));
        let p = style.and_then(|s| s.child("style:table-properties"));
        let master = style.and_then(|s| super::styles::master(s, p));
        let break_before = p.is_some_and(|p| p.attr("fo:break-before") == Some("page"));
        let mut props = p.map(properties).unwrap_or_default();
        props.shading = p.and_then(borders::read_shading).unwrap_or_default();
        // Borders kept apart without a gap are a gap too small to be seen.
        let model = p.and_then(|p| p.attr("table:border-model"));
        if !model.map_or(self.collapsing, |m| m == "collapsing") && props.spacing == Length::ZERO {
            props.spacing = Length(1);
        }
        let (above, below) = p.map_or_else(Default::default, |p| (margin(p, "top"), margin(p, "bottom")));
        let margins = p.map_or(Length::ZERO, |p| margin(p, "left") + margin(p, "right"));
        let aligned = p.and_then(|p| p.attr("table:align")).is_none_or(|a| a == "margins");
        let template = e.attr("table:template-name");
        let style = template.map(|t| self.style_id(StyleKind::Table, t).unwrap_or_else(|| StyleId(t.into())));
        let mut grid = Grid::default();
        self.table_parts(e, false, &mut grid)?;
        if grid.rows.is_empty() {
            return Ok(());
        }
        // A break asked by the first paragraph of the first cell moves the whole table, as in LibreOffice.
        let first = grid.rows.first().and_then(|r| r.cells.first()?.blocks.first()?.as_paragraph());
        let break_before = break_before || first.is_some_and(|p| p.props.page_break_before == Some(true));
        let columns = grid.widths.len().max(grid.columns);
        grid.widths.resize(columns, Length::ZERO);
        let room = self.room;
        if props.width == TableWidth::Relative(1.0) && aligned && margins != Length::ZERO {
            props.width = TableWidth::Fixed((room - margins).max(Length::pt(1.0)));
        }
        let total = match props.width {
            TableWidth::Fixed(w) => w,
            TableWidth::Relative(share) => room.scale(share),
            TableWidth::Auto => room,
        };
        distribute(&mut grid, total);
        self.apply_break(sink, master, false);
        // The model has no break on a table: it closes the paragraph before.
        if break_before && !sink.blocks.is_empty() {
            super::paragraph::append_break(&mut sink.blocks);
        }
        let id = NodeId::new();
        // The model has no room around a table yet; layout looks for this.
        if above > Length::ZERO || below > Length::ZERO {
            self.doc.meta.custom.insert(format!("rt:table-space:{}", id.0), format!("{} {}", above.0, below.0));
        }
        sink.push(Block::Table(Table { id, style, props, grid: grid.widths, rows: grid.rows, position: None }));
        Ok(())
    }

    fn table_parts(&mut self, e: &Element, header: bool, grid: &mut Grid) -> Result<()> {
        for child in e.elements() {
            match child.name.as_str() {
                "table:table-column" => {
                    let p = self.style_properties("table-column", child.attr("table:style-name"), "style:table-column-properties");
                    let width = p.and_then(|p| length(p, "style:column-width")).unwrap_or(Length::ZERO);
                    let share = p.and_then(|p| p.attr("style:rel-column-width")?.strip_suffix('*')?.parse::<f64>().ok());
                    let share = share.filter(|s| s.is_finite() && *s > 0.0 && *s < 1e12);
                    let cell = child.attr("table:default-cell-style-name").map(str::to_owned);
                    let count = repeat(child, "table:number-columns-repeated").min(MAX_COLUMNS.saturating_sub(grid.widths.len()));
                    grid.widths.extend(std::iter::repeat_n(width, count));
                    grid.cell_styles.extend(std::iter::repeat_n(cell, count));
                    grid.shares.extend(std::iter::repeat_n(share, count));
                }
                "table:table-row" => {
                    for _ in 0..repeat(child, "table:number-rows-repeated") {
                        self.row(child, header, grid)?
                    }
                }
                "table:table-header-rows" => self.table_parts(child, true, grid)?,
                "table:table-rows"
                | "table:table-row-group"
                | "table:table-columns"
                | "table:table-header-columns"
                | "table:table-column-group" => self.table_parts(child, header, grid)?,
                _ => {}
            }
        }
        Ok(())
    }

    /// Counts a cell against the limit that stops repeated rows and columns from filling memory.
    fn count_cell(&mut self) -> Result<()> {
        self.cells += 1;
        if self.cells > MAX_CELLS { Err(Error::TooLarge("too many table cells".into())) } else { Ok(()) }
    }

    fn row(&mut self, e: &Element, header: bool, grid: &mut Grid) -> Result<()> {
        let p = self.style_properties("table-row", e.attr("table:style-name"), "style:table-row-properties");
        let exact = p.and_then(|p| length(p, "style:row-height"));
        let mut row = Row {
            height: exact.or_else(|| p.and_then(|p| length(p, "style:min-row-height"))),
            exact: exact.is_some(),
            header,
            cant_split: p.is_some_and(|p| p.attr("fo:keep-together") == Some("always")),
            revision: None,
            cells: Vec::new(),
        };
        // Columns below `covered` belong to the cell just added.
        let (mut column, mut covered) = (0, 0);
        for child in e.elements() {
            let hidden = child.name == "table:covered-table-cell";
            if !hidden && child.name != "table:table-cell" {
                continue;
            }
            for _ in 0..repeat(child, "table:number-columns-repeated").min(MAX_COLUMNS) {
                if column >= MAX_COLUMNS {
                    return Err(Error::TooLarge("too many table columns".into()));
                }
                if hidden && column < covered {
                    column += 1;
                    continue;
                }
                self.count_cell()?;
                let below = grid.merges.get_mut(column).filter(|m| hidden && m.0 > 0);
                let spanned = if hidden { 1 } else { repeat(child, "table:number-columns-spanned").min(MAX_COLUMNS) };
                let inside: Length = grid.widths.iter().skip(column).take(spanned).copied().sum();
                let outer = self.room;
                if inside > Length::ZERO {
                    self.room = inside;
                }
                let cell = self.cell(child, grid.cell_styles.get(column).and_then(Option::as_deref));
                self.room = outer;
                let mut cell = cell?;
                if let Some(merge) = below {
                    merge.0 -= 1;
                    cell.merge = CellMerge::Continue;
                    cell.span = merge.1;
                } else if !hidden {
                    cell.span = repeat(child, "table:number-columns-spanned").min(MAX_COLUMNS) as u16;
                    let rows = repeat(child, "table:number-rows-spanned");
                    if rows > 1 {
                        cell.merge = CellMerge::Start;
                        if grid.merges.len() <= column {
                            grid.merges.resize(column + 1, (0, 0))
                        }
                        if let Some(slot) = grid.merges.get_mut(column) {
                            *slot = (rows - 1, cell.span)
                        }
                    }
                }
                covered = column + usize::from(cell.span);
                column += 1;
                row.cells.push(cell);
            }
        }
        let columns = row.cells.iter().map(|c| usize::from(c.span)).sum::<usize>();
        grid.columns = grid.columns.max(columns);
        if !row.cells.is_empty() {
            grid.rows.push(row)
        }
        Ok(())
    }

    fn cell(&mut self, e: &Element, default_style: Option<&str>) -> Result<Cell> {
        let name = e.attr("table:style-name").or(default_style);
        let p = self.style_properties("table-cell", name, "style:table-cell-properties").cloned().unwrap_or_default();
        let mut outline = Borders::default();
        if borders::has_borders(&p) {
            let [top, end, bottom, start] = borders::SIDES.map(|s| borders::read(&p, s));
            outline = Borders { top, end, bottom, start, ..outline };
        }
        let mut sink = Sink::plain();
        for child in e.elements().filter(|c| c.name != "office:annotation") {
            self.block(child, &mut sink)?;
        }
        Ok(Cell {
            borders: outline,
            shading: borders::read_shading(&p),
            padding: insets(&p),
            vertical: match p.attr("style:vertical-align") {
                Some("middle") => CellVertical::Center,
                Some("bottom") => CellVertical::Bottom,
                _ => CellVertical::Top,
            },
            blocks: sink.finish(),
            ..Cell::default()
        })
    }
}
