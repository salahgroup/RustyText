//! The strokes that draw a border line, whatever it surrounds.

use rt_core::{Color, Length, Point};
use rt_document::{Border, BorderStyle};
use rt_scene::Stroke;

/// True when the border draws something.
pub(crate) fn visible(border: &Border) -> bool {
    border.style != BorderStyle::None && border.width > Length::ZERO
}

fn dash(style: BorderStyle, width: Length) -> Vec<Length> {
    match style {
        BorderStyle::Dotted => vec![width, width],
        BorderStyle::Dashed => vec![width * 4, width * 2],
        BorderStyle::DotDash => vec![width * 4, width, width, width],
        BorderStyle::DotDotDash => vec![width * 4, width, width, width, width, width],
        _ => Vec::new(),
    }
}

/// Lines drawing `border` along a horizontal or vertical segment centred on `from`–`to`.
/// The width of a double or triple border is the whole band, gaps included.
pub(crate) fn strokes(border: Border, from: Point, to: Point) -> impl Iterator<Item = (Point, Point, Stroke)> {
    let width = border.width;
    let color = border.color.unwrap_or(Color::BLACK);
    let (count, each) = match border.style {
        BorderStyle::Double => (2, width / 3),
        BorderStyle::Triple => (3, width / 5),
        _ => (1, width),
    };
    let count = if visible(&border) { count } else { 0 };
    let dash = dash(border.style, width);
    (0..count).map(move |n| {
        let shift = if count > 1 { each * (2 * n) - (width - each) / 2 } else { Length::ZERO };
        let by = if from.y == to.y { Point::new(Length::ZERO, shift) } else { Point::new(shift, Length::ZERO) };
        (from.offset(by), to.offset(by), Stroke { color, width: each, dash: dash.clone() })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn border(style: BorderStyle) -> Border {
        Border { style, width: Length::pt(3.0), color: None, padding: Length::ZERO }
    }

    #[test]
    fn a_double_border_is_two_lines_inside_its_width() {
        let (a, b) = (Point::new(Length::ZERO, Length::pt(10.0)), Point::new(Length::pt(50.0), Length::pt(10.0)));
        let lines: Vec<_> = strokes(border(BorderStyle::Double), a, b).map(|s| (s.0.y, s.2.width)).collect();
        assert_eq!(lines, [(Length::pt(9.0), Length::pt(1.0)), (Length::pt(11.0), Length::pt(1.0))]);
        assert_eq!(strokes(border(BorderStyle::None), a, b).count(), 0);
        assert!(strokes(border(BorderStyle::Dotted), a, b).all(|s| !s.2.dash.is_empty()));
    }
}
