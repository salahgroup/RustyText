//! From scene units to PDF points, keeping hostile values finite.

use krilla::color::rgb;
use krilla::geom::{Path, PathBuilder, Point, Rect};
use krilla::num::NormalizedF32;
use krilla::paint::{Fill, Stroke, StrokeDash};
use rt_core::{Color, Length};

/// Far beyond any page, and still exact enough in `f32`.
const FAR: f64 = 1_000_000.0;

pub fn pt(v: Length) -> f32 {
    v.to_pt().clamp(-FAR, FAR) as f32
}

pub fn point(p: rt_core::Point) -> Point {
    Point::from_xy(pt(p.x), pt(p.y))
}

/// `None` when the rectangle has no surface.
pub fn rect(r: rt_core::Rect) -> Option<Rect> {
    let (w, h) = (pt(r.size.width), pt(r.size.height));
    (w > 0.0 && h > 0.0).then(|| Rect::from_xywh(pt(r.origin.x), pt(r.origin.y), w, h)).flatten()
}

pub fn rect_path(r: Rect) -> Option<Path> {
    let mut path = PathBuilder::new();
    path.push_rect(r);
    path.finish()
}

pub fn alpha(c: Color) -> NormalizedF32 {
    NormalizedF32::new(f32::from(c.a) / 255.0).unwrap_or(NormalizedF32::ONE)
}

pub fn fill(c: Color) -> Fill {
    Fill { paint: rgb::Color::new(c.r, c.g, c.b).into(), opacity: alpha(c), ..Fill::default() }
}

/// A solid or dashed line; a zero width is drawn as a hairline.
pub fn stroke(color: Color, width: f32, dash: &[Length]) -> Stroke {
    let array: Vec<f32> = dash.iter().map(|d| pt(*d).max(0.0)).collect();
    // A pattern without any length is forbidden by PDF.
    let dash = array.iter().any(|d| *d > 0.0).then_some(StrokeDash { array, offset: 0.0 });
    Stroke {
        paint: rgb::Color::new(color.r, color.g, color.b).into(),
        width: width.max(0.1),
        opacity: alpha(color),
        dash,
        ..Stroke::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hostile_values_stay_usable() {
        assert_eq!(pt(Length(i64::MAX)), FAR as f32);
        assert!(rect(rt_core::Rect::new(Length::ZERO, Length::ZERO, Length(-5), Length(5))).is_none());
        assert!(stroke(Color::BLACK, 1.0, &[Length::ZERO, Length(-1)]).dash.is_none());
        assert_eq!(stroke(Color::BLACK, 0.0, &[Length::pt(2.0)]).dash.map(|d| d.array), Some(vec![2.0]));
    }
}
