//! Primitives put on a page: runs of lines, table cells, borders and drawings.

use crate::borders;
use crate::fields::PageContext;
use crate::floats::{self, Frames};
use crate::limits;
use crate::measure::Measurer;
use crate::table::{CellBox, TableBox};
use crate::types::ParaBox;
use crate::units::{Unit, UnitKind, stack};
use rt_core::{Color, Length, Point, Rect};
use rt_document::{Border, CellVertical, Drawing, DrawingKind, Step, Story};
use rt_scene::Stroke;
use std::ops::Range;
use std::sync::Arc;

/// Frames and groups nested deeper than this are not laid out.
const MAX_NESTING: usize = 8;

#[derive(Clone, Debug)]
pub(crate) struct TextRun {
    /// Left of the column and top of the first line shown.
    pub at: Point,
    pub para: Arc<ParaBox>,
    pub lines: Range<usize>,
    pub story: Story,
    pub path: Vec<Step>,
    /// Column, cell or frame the text is in.
    pub area: Rect,
    /// Whether the top and bottom borders of the paragraph are drawn here.
    pub edges: (bool, bool),
}

#[derive(Clone, Debug)]
pub(crate) enum Placed {
    Text(TextRun),
    Fill { area: Rect, color: Color },
    Rule { from: Point, to: Point, stroke: Stroke },
    Drawing { area: Rect, drawing: Arc<Drawing>, behind: bool },
}

/// Two placed things look the same; where the text comes from does not matter.
impl PartialEq for Placed {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Text(a), Self::Text(b)) => a.at == b.at && a.lines == b.lines && a.edges == b.edges && Arc::ptr_eq(&a.para, &b.para),
            (Self::Fill { area, color }, Self::Fill { area: a, color: c }) => area == a && color == c,
            (Self::Rule { from, to, stroke }, Self::Rule { from: f, to: t, stroke: s }) => from == f && to == t && stroke == s,
            (Self::Drawing { area, drawing, behind }, Self::Drawing { area: a, drawing: d, behind: b }) => {
                area == a && behind == b && (Arc::ptr_eq(drawing, d) || drawing == d)
            }
            _ => false,
        }
    }
}

/// Where a flow of units goes: its story, the path before each block, and the area that holds it.
#[derive(Clone, Copy)]
pub(crate) struct Target<'a> {
    pub story: Story,
    pub path: &'a [Step],
    pub area: Rect,
    pub page: PageContext<'a>,
}

impl Target<'_> {
    fn path_to(&self, rest: &[Step]) -> Vec<Step> {
        self.path.iter().chain(rest).copied().collect()
    }
}

/// Puts a run of lines of one paragraph on the page, with its inline drawings.
pub(crate) fn lines(m: &mut Measurer<'_>, out: &mut Vec<Placed>, run: TextRun, page: &PageContext<'_>) {
    let Some(first) = run.para.lines.get(run.lines.start).map(|l| l.top) else { return };
    let mut frames = Vec::new();
    for line in run.para.lines.get(run.lines.clone()).unwrap_or_default() {
        for (area, drawing) in &line.inline_drawings {
            let origin = Point::new(run.at.x, run.at.y + line.top - first);
            frames.push((Rect { origin: origin.offset(area.origin), size: area.size }, drawing.clone()));
        }
    }
    out.push(Placed::Text(run));
    for (area, drawing) in frames {
        drawing_at(m, out, &drawing, area, false, page, 0);
    }
}

/// Places units stacked from `origin`; `units[0]` goes at the top.
pub(crate) fn units(m: &mut Measurer<'_>, out: &mut Vec<Placed>, units: &[Unit], origin: Point, to: &Target<'_>) {
    let Some(start) = units.first().map(|u| u.top) else { return };
    let mut i = 0;
    while let Some(unit) = units.get(i) {
        let y = origin.y + unit.top - start;
        match &unit.kind {
            UnitKind::Line { para, line } => {
                let more = units.iter().skip(i + 1).take_while(|u| u.path == unit.path && matches!(&u.kind, UnitKind::Line { .. })).count();
                let run = TextRun {
                    at: Point::new(origin.x, y),
                    para: para.clone(),
                    lines: *line..line + more + 1,
                    story: to.story,
                    path: to.path_to(&unit.path),
                    area: to.area,
                    edges: (*line == 0, line + more + 1 == para.lines.len()),
                };
                lines(m, out, run, &to.page);
                // The body places these itself, so that its text goes around them.
                let top = y - para.lines.get(*line).map_or(Length::ZERO, |l| l.top);
                let anchored = para.lines.iter().skip(*line).take(more + 1).flat_map(|l| &l.anchored);
                for (_, drawing) in anchored {
                    let frames = Frames {
                        page: to.page.sheet.0,
                        margin: to.page.sheet.1,
                        column: (origin.x, to.area.size.width),
                        paragraph: top,
                        even_page: to.page.number % 2 == 0,
                    };
                    let drawing = grown(m, drawing.clone(), &to.page);
                    if let Some((area, _, behind)) = floats::locate(&drawing, &frames) {
                        drawing_at(m, out, &drawing, area, behind, &to.page, 0);
                    }
                }
                i += more + 1;
            }
            UnitKind::Row { table, row } => {
                let path = to.path_to(&unit.path);
                let cuts = full_row(table, *row);
                let target = Target { path: &path, ..*to };
                self::row(m, out, table, *row, &cuts, Point::new(origin.x, y), unit.height, &target);
                i += 1;
            }
        }
    }
}

/// Units of each cell shown on one page.
pub(crate) fn full_row(table: &TableBox, row: usize) -> Vec<Range<usize>> {
    table.rows.get(row).map_or_else(Vec::new, |r| r.cells.iter().map(|c| 0..c.units.len()).collect())
}

/// Height of the part of a cell that holds the units `cut`.
pub(crate) fn cut_height(cell: &CellBox, cut: &Range<usize>) -> Length {
    let units = cell.units.get(cut.clone()).unwrap_or_default();
    let content = match (units.first(), units.last()) {
        (Some(a), Some(b)) if cut.end < cell.units.len() || cut.start > 0 => b.top + b.height - a.top,
        (Some(_), Some(_)) => cell.content,
        _ => Length::ZERO,
    };
    content + cell.pad.top + cell.pad.bottom + cell.borders[0].map_or(Length::ZERO, |b| b.width)
}

/// Places one row, or the part of it given by `cuts`, `height` high.
#[allow(clippy::too_many_arguments)] // Each is a different thing: what, which part, where.
pub(crate) fn row(
    m: &mut Measurer<'_>,
    out: &mut Vec<Placed>,
    table: &TableBox,
    index: usize,
    cuts: &[Range<usize>],
    origin: Point,
    height: Length,
    to: &Target<'_>,
) {
    let Some(row) = table.rows.get(index) else { return };
    let x = origin.x + table.left;
    for (cell, cut) in row.cells.iter().zip(cuts) {
        if cell.rows == 0 {
            continue;
        }
        let below: Length = table.rows.iter().skip(index + 1).take(cell.rows - 1).map(|r| r.height).sum();
        let area = Rect::new(x + cell.x, origin.y, cell.width, height + below);
        if let Some(color) = cell.shading {
            out.push(Placed::Fill { area, color });
        }
        let used = cut_height(cell, cut);
        let free = (area.size.height - used).max(Length::ZERO);
        let drop = match cell.vertical {
            CellVertical::Top => Length::ZERO,
            CellVertical::Center => free / 2,
            CellVertical::Bottom => free,
        };
        let all = cell.units.get(cut.clone()).unwrap_or_default();
        // An exact row height cuts what does not fit.
        let fits = |u: &&Unit| !row.exact || u.top - all.first().map_or(Length::ZERO, |f| f.top) < height;
        let shown = all.get(..all.iter().take_while(fits).count()).unwrap_or_default();
        let top = cell.pad.top + cell.borders[0].map_or(Length::ZERO, |b| b.width) + drop;
        // Space before the first paragraph stays above it.
        let lead = shown.first().filter(|_| cut.start == 0).map_or(Length::ZERO, |u| u.top);
        let mut path = to.path.to_vec();
        path.push(Step::Cell { row: cell.origin.unwrap_or(index), cell: cell.cell });
        let target = Target { story: to.story, path: &path, area, page: to.page };
        units(m, out, shown, Point::new(x + cell.x + cell.pad.left, origin.y + top + lead), &target);
        cell_borders(out, cell, area);
    }
}

fn cell_borders(out: &mut Vec<Placed>, cell: &CellBox, area: Rect) {
    let (l, t, r, b) = (area.origin.x, area.origin.y, area.right(), area.bottom());
    let edges = [((l, t), (r, t)), ((r, t), (r, b)), ((l, b), (r, b)), ((l, t), (l, b))];
    for (border, (from, to)) in cell.borders.iter().zip(edges) {
        if let Some(border) = border {
            rule(out, *border, Point::new(from.0, from.1), Point::new(to.0, to.1));
        }
    }
}

/// Draws a border line, twice for the double styles.
pub(crate) fn rule(out: &mut Vec<Placed>, border: Border, from: Point, to: Point) {
    out.extend(borders::strokes(border, from, to).map(|(from, to, stroke)| Placed::Rule { from, to, stroke }));
}

/// A text frame made as tall as its text: the height written for one that grows is only its least.
pub(crate) fn grown(m: &mut Measurer<'_>, drawing: Arc<Drawing>, page: &PageContext<'_>) -> Arc<Drawing> {
    let DrawingKind::TextFrame { blocks, padding, .. } = &drawing.kind else { return drawing };
    let pad = limits::insets(*padding);
    let width = drawing.size.width - pad.left - pad.right;
    if blocks.is_empty() || width <= Length::ZERO || m.nesting > MAX_NESTING {
        return drawing;
    }
    m.nesting += 1;
    let (_, height) = stack(blocks.iter().map(|b| m.block(b, width, page, 1)));
    m.nesting -= 1;
    let needed = limits::size(height + pad.top + pad.bottom);
    if needed <= drawing.size.height {
        return drawing;
    }
    let mut taller = (*drawing).clone();
    taller.size.height = needed;
    Arc::new(taller)
}

/// Places a drawing and the text it holds.
pub(crate) fn drawing_at(
    m: &mut Measurer<'_>,
    out: &mut Vec<Placed>,
    drawing: &Arc<Drawing>,
    area: Rect,
    behind: bool,
    page: &PageContext<'_>,
    depth: usize,
) {
    // Frames inside frames recurse through their lines as well: count them in one place.
    if m.nesting > MAX_NESTING {
        return;
    }
    out.push(Placed::Drawing { area, drawing: drawing.clone(), behind });
    let (blocks, pad) = match &drawing.kind {
        DrawingKind::TextFrame { blocks, padding, .. } => (blocks, *padding),
        DrawingKind::Shape(shape) => (&shape.blocks, crate::table::default_padding()),
        DrawingKind::Group(children) if depth < MAX_NESTING => {
            for (offset, child) in children {
                let at = Point::new(limits::length(offset.x), limits::length(offset.y));
                let child = limits::drawing(child);
                let inner = Rect { origin: area.origin.offset(at), size: child.size };
                drawing_at(m, out, &Arc::new(child), inner, behind, page, depth + 1);
            }
            return;
        }
        _ => return,
    };
    let inner = area.inset(&limits::insets(pad));
    if blocks.is_empty() || depth >= MAX_NESTING || inner.size.width <= Length::ZERO {
        return;
    }
    let (stacked, _) = stack(blocks.iter().map(|b| m.block(b, inner.size.width, page, depth + 1)));
    let shown = stacked.iter().take_while(|u| u.top < inner.size.height.max(Length::pt(1.0))).count();
    let target = Target { story: Story::Frame(drawing.id), path: &[], area, page: *page };
    m.nesting += 1;
    // `units` starts at its first line: a frame keeps the space above that one, as LibreOffice does.
    let above = stacked.first().map_or(Length::ZERO, |u| u.top);
    let origin = inner.origin.offset(Point::new(Length::ZERO, above));
    units(m, out, stacked.get(..shown).unwrap_or_default(), origin, &target);
    m.nesting -= 1;
}
