//! Turns the things placed on a page into the items a renderer draws.

use crate::borders;
use crate::pages::PageBuild;
use crate::place::{Placed, TextRun};
use crate::units::border_room;
use rt_core::{Length, Point, Rect};
use rt_document::{Border, BorderStyle, Drawing, DrawingKind, ShapeKind};
use rt_scene::{GlyphRun, Insets01, Item, Link, LinkTarget, Page, PathStep};
use std::collections::HashMap;

pub(crate) type Bookmarks = HashMap<String, (usize, Point)>;

/// Path commands read from a shape; more are ignored.
const MAX_PATH_STEPS: usize = 4096;

pub(crate) fn page(build: &PageBuild, bookmarks: &Bookmarks) -> Page {
    let mut out = Page::new(build.size);
    out.background = build.background;
    for placed in &build.items {
        if let Placed::Drawing { area, drawing, behind: true } = placed {
            drawing_items(&mut out.items, drawing, *area);
        }
    }
    // Left edge and bottom of the last bordered paragraph, to close the sides of a shared box.
    let mut open = None;
    for placed in &build.items {
        match placed {
            Placed::Text(run) => open = text(&mut out, run, bookmarks, open),
            Placed::Fill { area, color } => out.items.push(Item::Rect { area: *area, fill: *color }),
            Placed::Rule { from, to, stroke } => out.items.push(Item::Line { from: *from, to: *to, stroke: stroke.clone() }),
            Placed::Drawing { area, drawing, behind: false } => drawing_items(&mut out.items, drawing, *area),
            Placed::Drawing { .. } => {}
        }
    }
    page_borders(&mut out.items, build);
    out
}

/// Draws a run of lines; returns the left edge and bottom of its bordered box.
fn text(out: &mut Page, run: &TextRun, bookmarks: &Bookmarks, open: Option<(Length, Length)>) -> Option<(Length, Length)> {
    let para = &run.para;
    let lines = para.lines.get(run.lines.clone()).unwrap_or_default();
    let (first, last) = (lines.first()?, lines.last()?);
    let borders = &para.borders;
    let room = |border: Option<Border>| border_room(border);
    let y1 = run.at.y + last.top + last.height - first.top + if run.edges.1 { room(borders.bottom) } else { Length::ZERO };
    // The border stands outside the indents: the text stays aligned with its neighbours.
    let x0 = run.at.x + para.left - room(borders.start);
    let x1 = run.at.x + para.right + room(borders.end);
    let shared = !run.edges.0 && run.lines.start == 0;
    let above = open.filter(|&(x, y)| shared && x == x0 && y < run.at.y).map(|o| o.1);
    let y0 = above.unwrap_or(run.at.y - if run.edges.0 { room(borders.top) } else { Length::ZERO });
    if let Some(fill) = para.shading.fill {
        out.items.push(Item::Rect { area: Rect::new(x0, y0, x1 - x0, y1 - y0), fill });
    }
    for line in lines {
        let origin = Point::new(run.at.x, run.at.y + line.top - first.top);
        let moved = |area: Rect| Rect { origin: origin.offset(area.origin), size: area.size };
        let deco = |behind| line.decos.iter().filter(move |d| d.behind == behind);
        out.items.extend(deco(true).map(|d| Item::Rect { area: moved(d.area), fill: d.color }));
        let seen = line.runs.iter().filter(|r| r.color.a > 0);
        out.items.extend(seen.map(|r| Item::Glyphs(GlyphRun { origin: origin.offset(r.origin), ..r.clone() })));
        out.items.extend(deco(false).map(|d| Item::Rect { area: moved(d.area), fill: d.color }));
        for (area, url) in &line.links {
            let target = match url.strip_prefix('#') {
                Some(name) => bookmarks.get(name).map(|&(index, at)| LinkTarget::Page { index, at }),
                None => Some(LinkTarget::Url(url.clone())),
            };
            if let Some(target) = target {
                out.links.push(Link { area: moved(*area), target });
            }
        }
    }
    // Lines are centred half their width inside the box.
    let half = |border: Option<Border>| border.map_or(Length::ZERO, |b| b.width / 2);
    let (left, right) = (x0 + half(borders.start), x1 - half(borders.end));
    let (top, bottom) = (y0 + half(borders.top), y1 - half(borders.bottom));
    let mut edge = |border: Option<Border>, from: (Length, Length), to: (Length, Length)| {
        let Some(border) = border else { return };
        let lines = borders::strokes(border, Point::new(from.0, from.1), Point::new(to.0, to.1));
        out.items.extend(lines.map(|(from, to, stroke)| Item::Line { from, to, stroke }));
    };
    if run.edges.0 {
        edge(borders.top, (x0, top), (x1, top));
    } else if run.lines.start == 0 {
        edge(borders.inside_horizontal, (x0, y0), (x1, y0));
    }
    if run.edges.1 {
        edge(borders.bottom, (x0, bottom), (x1, bottom));
    }
    edge(borders.start, (left, y0), (left, y1));
    edge(borders.end, (right, y0), (right, y1));
    let boxed = borders.start.is_some() || borders.end.is_some();
    boxed.then_some((x0, y1))
}

fn page_borders(out: &mut Vec<Item>, build: &PageBuild) {
    let Some(borders) = &build.borders else { return };
    let (body, size) = (build.body, build.size);
    let inset = |b: Option<Border>| b.map_or(Length::ZERO, |b| b.padding);
    let (top, right, bottom, left) = if borders.from_text {
        (
            body.origin.y - inset(borders.top),
            body.right() + inset(borders.right),
            body.bottom() + inset(borders.bottom),
            body.origin.x - inset(borders.left),
        )
    } else {
        (inset(borders.top), size.width - inset(borders.right), size.height - inset(borders.bottom), inset(borders.left))
    };
    for (border, from, to) in [
        (borders.top, (left, top), (right, top)),
        (borders.right, (right, top), (right, bottom)),
        (borders.bottom, (left, bottom), (right, bottom)),
        (borders.left, (left, top), (left, bottom)),
    ] {
        if let Some(b) = border {
            let lines = borders::strokes(b, Point::new(from.0, from.1), Point::new(to.0, to.1));
            out.extend(lines.map(|(from, to, stroke)| Item::Line { from, to, stroke }));
        }
    }
}

fn drawing_items(out: &mut Vec<Item>, drawing: &Drawing, area: Rect) {
    let mut items = Vec::new();
    let stroke = drawing.border.filter(borders::visible).and_then(|b| {
        let b = Border { style: if b.style == BorderStyle::Double { BorderStyle::Single } else { b.style }, ..b };
        borders::strokes(b, Point::default(), Point::default()).next().map(|line| line.2)
    });
    let (x0, y0, x1, y1) = (area.origin.x, area.origin.y, area.right(), area.bottom());
    let outline = || {
        let corner = |x, y| PathStep::Line(Point::new(x, y));
        vec![PathStep::Move(Point::new(x0, y0)), corner(x1, y0), corner(x1, y1), corner(x0, y1), PathStep::Close]
    };
    match &drawing.kind {
        DrawingKind::Image { media, crop, opacity } => {
            let source = Insets01 { top: crop.top, right: crop.right, bottom: crop.bottom, left: crop.left };
            items.push(Item::Image { area, media: media.clone(), source, opacity: *opacity });
            if let Some(stroke) = stroke {
                items.push(Item::Path { path: outline(), fill: None, stroke: Some(stroke) });
            }
        }
        DrawingKind::TextFrame { fill, .. } => {
            if fill.is_some() || stroke.is_some() {
                items.push(Item::Path { path: outline(), fill: *fill, stroke });
            }
        }
        DrawingKind::Shape(shape) => {
            let path = shape_path(&shape.kind, area).unwrap_or_else(outline);
            items.push(Item::Path { path, fill: shape.fill, stroke });
        }
        DrawingKind::Group(_) => {}
    }
    let turned = drawing.rotation % 360.0 != 0.0 || drawing.flip_horizontal || drawing.flip_vertical;
    if turned && !items.is_empty() {
        out.push(Item::Group {
            area,
            rotation: drawing.rotation,
            flip_horizontal: drawing.flip_horizontal,
            flip_vertical: drawing.flip_vertical,
            clip: false,
            items,
        });
    } else {
        out.append(&mut items);
    }
}

/// Outline of a shape filling `area`; `None` for a plain rectangle.
fn shape_path(kind: &ShapeKind, area: Rect) -> Option<Vec<PathStep>> {
    let at = |x: f64, y: f64| Point::new(area.origin.x + area.size.width.scale(x), area.origin.y + area.size.height.scale(y));
    let (line, curve) = (
        |x, y| PathStep::Line(at(x, y)),
        |a: (f64, f64), b: (f64, f64), c: (f64, f64)| PathStep::Curve(at(a.0, a.1), at(b.0, b.1), at(c.0, c.1)),
    );
    // Distance of the control points that draws a quarter circle.
    const K: f64 = 0.552_284_75;
    let ellipse = |rx: f64, ry: f64| {
        let (cx, cy) = (rx * K, ry * K);
        vec![
            PathStep::Move(at(rx, 0.0)),
            line(1.0 - rx, 0.0),
            curve((1.0 - rx + cx, 0.0), (1.0, ry - cy), (1.0, ry)),
            line(1.0, 1.0 - ry),
            curve((1.0, 1.0 - ry + cy), (1.0 - rx + cx, 1.0), (1.0 - rx, 1.0)),
            line(rx, 1.0),
            curve((rx - cx, 1.0), (0.0, 1.0 - ry + cy), (0.0, 1.0 - ry)),
            line(0.0, ry),
            curve((0.0, ry - cy), (rx - cx, 0.0), (rx, 0.0)),
            PathStep::Close,
        ]
    };
    Some(match kind {
        ShapeKind::Rectangle => return None,
        ShapeKind::Ellipse => ellipse(0.5, 0.5),
        ShapeKind::RoundedRectangle { radius } => {
            let r = radius.clamp(0.0, 0.5);
            ellipse(r, r)
        }
        ShapeKind::Line => vec![PathStep::Move(at(0.0, 0.0)), line(1.0, 1.0)],
        ShapeKind::Arrow => vec![
            PathStep::Move(at(0.0, 0.3)),
            line(0.65, 0.3),
            line(0.65, 0.0),
            line(1.0, 0.5),
            line(0.65, 1.0),
            line(0.65, 0.7),
            line(0.0, 0.7),
            PathStep::Close,
        ],
        ShapeKind::Triangle => vec![PathStep::Move(at(0.5, 0.0)), line(1.0, 1.0), line(0.0, 1.0), PathStep::Close],
        ShapeKind::Path(text) => unit_path(text, at),
    })
}

/// Reads the absolute `M`, `L`, `C` and `Z` commands of an SVG path in a unit square.
fn unit_path(text: &str, at: impl Fn(f64, f64) -> Point) -> Vec<PathStep> {
    let mut out = Vec::new();
    let mut command = ' ';
    let mut numbers: Vec<f64> = Vec::new();
    let spaced: String = text.chars().flat_map(|c| if c.is_ascii_alphabetic() && c != 'e' { vec![' ', c, ' '] } else { vec![c] }).collect();
    for token in spaced.split([' ', ',', '\n', '\t']).filter(|t| !t.is_empty()) {
        if out.len() >= MAX_PATH_STEPS {
            break;
        }
        if let Ok(v) = token.parse::<f64>() {
            numbers.push(v.clamp(-10.0, 10.0));
        } else {
            command = token.chars().next().unwrap_or(' ');
            numbers.clear();
            if command == 'Z' || command == 'z' {
                out.push(PathStep::Close);
            }
        }
        match (command, numbers.as_slice()) {
            ('M', &[x, y]) => {
                out.push(PathStep::Move(at(x, y)));
                (command, numbers) = ('L', Vec::new());
            }
            ('L', &[x, y]) => {
                out.push(PathStep::Line(at(x, y)));
                numbers.clear();
            }
            ('C', &[a, b, c, d, e, f]) => {
                out.push(PathStep::Curve(at(a, b), at(c, d), at(e, f)));
                numbers.clear();
            }
            _ => {}
        }
    }
    out
}
