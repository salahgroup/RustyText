//! Rectangles, lines and paths.

use crate::canvas::{Canvas, skia_color};
use crate::items::Painter;
use rt_core::{Color, Point, Rect};
use rt_scene::{PathStep, Stroke};
use tiny_skia::{FillRule, Paint, Path, PathBuilder, StrokeDash, Transform};

/// Most dashes drawn for one line; a finer pattern is drawn full.
const MAX_DASHES: f64 = 100_000.0;

pub(crate) fn paint(color: Color) -> Paint<'static> {
    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    paint.set_color(skia_color(color));
    paint
}

/// Dash lengths ready for a renderer: an even count, scaled by `unit`; `None` draws a full line.
/// `length` is the approximate length of what is stroked, in the same unit as the result.
pub fn dashes(dash: &[rt_core::Length], unit: f64, length: f64) -> Option<Vec<f32>> {
    let mut out: Vec<f32> = dash.iter().take(32).map(|d| (d.to_pt().max(0.0) * unit) as f32).collect();
    if out.len() % 2 == 1 {
        out.extend_from_within(..);
    }
    let period: f64 = out.iter().map(|&d| f64::from(d)).sum();
    (period > 0.0 && length / period * (out.len() as f64) < MAX_DASHES).then_some(out)
}

/// Rough length of a path, never shorter than the real one.
pub fn length(steps: &[PathStep]) -> f64 {
    let distance = |a: Point, b: Point| (a.x - b.x).to_pt().hypot((a.y - b.y).to_pt());
    let (mut at, mut start, mut total) = (Point::default(), Point::default(), 0.0);
    for step in steps {
        match *step {
            PathStep::Move(p) => (at, start) = (p, p),
            PathStep::Line(p) => {
                total += distance(at, p);
                at = p;
            }
            PathStep::Curve(a, b, p) => {
                total += distance(at, a) + distance(a, b) + distance(b, p);
                at = p;
            }
            PathStep::Close => {
                total += distance(at, start);
                at = start;
            }
        }
    }
    total
}

impl Painter<'_> {
    pub fn fill_rect(&mut self, canvas: &mut Canvas, area: &Rect, fill: Color, to_page: Transform) {
        let Some(rect) = self.rect(area) else { return };
        let transform = canvas.local(to_page);
        let (mut pixmap, mask) = canvas.parts();
        pixmap.fill_rect(rect, &paint(fill), transform, mask);
    }

    pub fn line(&mut self, canvas: &mut Canvas, from: Point, to: Point, stroke: &Stroke, to_page: Transform) {
        let mut path = PathBuilder::new();
        let (from_px, to_px) = (self.point(from), self.point(to));
        path.move_to(from_px.0, from_px.1);
        path.line_to(to_px.0, to_px.1);
        if let Some(path) = path.finish() {
            self.stroke(canvas, &path, stroke, length(&[PathStep::Move(from), PathStep::Line(to)]), to_page);
        }
    }

    pub fn path(&mut self, canvas: &mut Canvas, steps: &[PathStep], fill: Option<Color>, stroke: Option<&Stroke>, to_page: Transform) {
        let mut builder = PathBuilder::new();
        for step in steps {
            match *step {
                PathStep::Move(p) => {
                    let p = self.point(p);
                    builder.move_to(p.0, p.1);
                }
                PathStep::Line(p) => {
                    let p = self.point(p);
                    builder.line_to(p.0, p.1);
                }
                PathStep::Curve(a, b, p) => {
                    let (a, b, p) = (self.point(a), self.point(b), self.point(p));
                    builder.cubic_to(a.0, a.1, b.0, b.1, p.0, p.1);
                }
                PathStep::Close => builder.close(),
            }
        }
        let Some(path) = builder.finish() else { return };
        if let Some(fill) = fill {
            let transform = canvas.local(to_page);
            let (mut pixmap, mask) = canvas.parts();
            pixmap.fill_path(&path, &paint(fill), FillRule::Winding, transform, mask);
        }
        if let Some(stroke) = stroke {
            self.stroke(canvas, &path, stroke, length(steps), to_page);
        }
    }

    fn stroke(&self, canvas: &mut Canvas, path: &Path, stroke: &Stroke, length: f64, to_page: Transform) {
        let skia = tiny_skia::Stroke {
            width: self.px(stroke.width).max(0.0),
            dash: dashes(&stroke.dash, self.scale, length * self.scale).and_then(|d| StrokeDash::new(d, 0.0)),
            ..tiny_skia::Stroke::default()
        };
        let transform = canvas.local(to_page);
        let (mut pixmap, mask) = canvas.parts();
        pixmap.stroke_path(path, &paint(stroke.color), &skia, transform, mask);
    }
}
