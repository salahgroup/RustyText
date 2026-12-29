//! Floating drawings: where they sit and the room they take from the text.

use crate::text::Slot;
use rt_core::{Length, Rect, Size};
use rt_document::{Anchor, Drawing, HorizontalAlign, HorizontalFrom, VerticalAlign, VerticalFrom, Wrap};

/// No word fits in less: narrower gaps are skipped.
const NARROWEST: Length = Length(10 * Length::PER_POINT);

#[derive(Clone, Copy, Debug)]
pub(crate) struct Float {
    /// The drawing with the gap kept around it.
    pub area: Rect,
    pub wrap: Wrap,
}

pub(crate) struct Frames {
    pub page: Size,
    pub margin: Rect,
    pub column: (Length, Length),
    /// Top of the paragraph holding the anchor.
    pub paragraph: Length,
    pub even_page: bool,
}

/// True for a drawing whose height on the page depends on where its paragraph is.
pub(crate) fn follows_text(drawing: &Drawing) -> bool {
    matches!(drawing.anchor, Anchor::Floating { vertical: (VerticalFrom::Paragraph | VerticalFrom::Line, _), behind_text: false, .. })
}

/// Place of a floating drawing, its wrap, and whether it goes behind the text.
pub(crate) fn locate(drawing: &Drawing, frames: &Frames) -> Option<(Rect, Float, bool)> {
    let Anchor::Floating { horizontal, vertical, wrap, distance, behind_text, .. } = &drawing.anchor else { return None };
    let size = drawing.size;
    let (left, width) = match horizontal.0 {
        HorizontalFrom::Page => (Length::ZERO, frames.page.width),
        HorizontalFrom::Margin => (frames.margin.origin.x, frames.margin.size.width),
        HorizontalFrom::Column | HorizontalFrom::Character => frames.column,
    };
    let right = left + width - size.width;
    let x = match horizontal.1 {
        HorizontalAlign::Offset(o) => left + o,
        HorizontalAlign::Left => left,
        HorizontalAlign::Center => left + (width - size.width) / 2,
        HorizontalAlign::Right => right,
        HorizontalAlign::Inside => {
            if frames.even_page {
                right
            } else {
                left
            }
        }
        HorizontalAlign::Outside => {
            if frames.even_page {
                left
            } else {
                right
            }
        }
    };
    let (top, height) = match vertical.0 {
        VerticalFrom::Page => (Length::ZERO, frames.page.height),
        VerticalFrom::Margin => (frames.margin.origin.y, frames.margin.size.height),
        VerticalFrom::Paragraph | VerticalFrom::Line => (frames.paragraph, size.height),
    };
    let y = match vertical.1 {
        VerticalAlign::Offset(o) => top + o,
        VerticalAlign::Top => top,
        VerticalAlign::Center => top + (height - size.height) / 2,
        VerticalAlign::Bottom => top + height - size.height,
    };
    let area = Rect { origin: rt_core::Point::new(x, y), size };
    let around = Rect::new(
        x - distance.left,
        y - distance.top,
        size.width + distance.left + distance.right,
        size.height + distance.top + distance.bottom,
    );
    Some((area, Float { area: around, wrap: *wrap }, *behind_text))
}

/// A piece of the row at `y` that no drawing covers, in a column `(left, width)`. With `after`, the piece
/// that follows it on the same row; without, the first one, moving down until there is one.
pub(crate) fn slot(floats: &[Float], y: Length, height: Length, column: (Length, Length), after: Option<Slot>, rtl: bool) -> Option<Slot> {
    let (left, width) = column;
    let mut at = y;
    // Each pass goes under one more drawing at least, so this ends.
    for _ in 0..=floats.len() {
        let covers = |f: &&Float| {
            let a = f.area;
            f.wrap != Wrap::None && a.bottom() > at && a.origin.y < at + height && a.right() > left && a.origin.x < left + width
        };
        let mut taken: Vec<(Length, Length)> = floats
            .iter()
            .filter(covers)
            .map(|f| match f.wrap {
                Wrap::TopAndBottom => (left, left + width),
                _ => (f.area.origin.x, f.area.right()),
            })
            .collect();
        taken.push((left + width, left + width));
        taken.sort();
        let mut from = left;
        let mut pieces = Vec::with_capacity(taken.len());
        for (start, end) in taken {
            if start - from >= NARROWEST {
                pieces.push(Slot { left: from - left, right: start - left, skip: at - y });
            }
            from = from.max(end);
        }
        let next = match after {
            None if rtl => pieces.last(),
            None => pieces.first(),
            Some(done) if rtl => pieces.iter().rev().find(|p| p.right <= done.left),
            Some(done) => pieces.iter().find(|p| p.left >= done.right),
        };
        if next.is_some() || after.is_some() {
            return next.copied();
        }
        match floats.iter().filter(covers).map(|f| f.area.bottom()).min() {
            Some(below) => at = below,
            None => break,
        }
    }
    after.is_none().then_some(Slot { left: Length::ZERO, right: width, skip: at - y })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_fills_both_sides_of_a_drawing_or_goes_under() {
        let pt = |v| Length::pt(v);
        let float = |x, w, wrap| Float { area: Rect::new(pt(x), pt(100.0), pt(w), pt(50.0)), wrap };
        let column = (pt(50.0), pt(400.0));
        let at = |floats: &[Float], y, after| slot(floats, pt(y), pt(12.0), column, after, false);
        let sides = |s: Option<Slot>| s.map(|s| (s.left, s.right, s.skip));
        let middle = [float(150.0, 100.0, Wrap::Square)];
        let first = at(&middle, 110.0, None);
        assert_eq!(sides(first), Some((pt(0.0), pt(100.0), pt(0.0))));
        let second = at(&middle, 110.0, first);
        assert_eq!(sides(second), Some((pt(200.0), pt(400.0), pt(0.0))));
        assert_eq!(at(&middle, 110.0, second), None);
        let touching = [float(50.0, 100.0, Wrap::Square), float(150.0, 100.0, Wrap::Square)];
        assert_eq!(sides(at(&touching, 110.0, None)), Some((pt(200.0), pt(400.0), pt(0.0))));
        assert_eq!(sides(at(&[float(50.0, 400.0, Wrap::Square)], 110.0, None)), Some((pt(0.0), pt(400.0), pt(40.0))));
        assert_eq!(at(&[float(60.0, 10.0, Wrap::TopAndBottom)], 95.0, None).map(|s| s.skip), Some(pt(55.0)));
        assert_eq!(at(&[float(50.0, 100.0, Wrap::None)], 110.0, None).map(|s| s.left), Some(Length::ZERO));
        assert_eq!(at(&middle, 150.0, None).map(|s| s.right), Some(pt(400.0)));
    }
}
