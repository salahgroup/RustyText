//! Underlines, strikes, highlights and links of a line, from the places of its clusters.

use super::input::Span;
use crate::types::{Deco, LineBox};
use rt_core::{Color, Length, Rect};
use rt_document::UnderlineStyle;
use rt_fonts::FontMetrics;

/// One cluster on a line, in visual order.
pub(super) struct Placed<'a> {
    pub span: &'a Span,
    pub metrics: FontMetrics,
    pub left: Length,
    pub width: Length,
    pub space: bool,
    /// Trailing spaces and the list label gap are not underlined.
    pub marked: bool,
}

/// Highlight behind the text, lines through and under it, and clickable areas.
pub(super) fn decorate(line: &mut LineBox, placed: &[Placed<'_>]) {
    for p in placed.iter().filter(|p| p.width > Length::ZERO) {
        let format = &p.span.format;
        let unit = p.span.size.0 as f64 / p.metrics.units_per_em;
        let size = |v: f64| Length((v * unit).round() as i64);
        let baseline = line.baseline - p.span.raise;
        if let Some(color) = format.highlight {
            push(&mut line.decos, Rect::new(p.left, Length::ZERO, p.width, line.height), color, true);
        }
        if let Some(url) = &p.span.link {
            let area = Rect::new(p.left, Length::ZERO, p.width, line.height);
            match line.links.last_mut() {
                Some((last, u)) if u == url && last.right() == area.origin.x => last.size.width += area.size.width,
                _ => line.links.push((area, url.clone())),
            }
        }
        if !p.marked {
            continue;
        }
        let ink = p.span.color();
        let underline = format.underline;
        let style = if p.span.inserted && underline.style == UnderlineStyle::None { UnderlineStyle::Single } else { underline.style };
        if style != UnderlineStyle::None && !(underline.words_only && p.space) {
            let color = underline.color.unwrap_or(ink);
            let thick = size(p.metrics.underline_size).max(Length::pt(0.4));
            let top = baseline + size(p.metrics.underline_depth);
            underline_line(&mut line.decos, style, p.left, p.width, top, thick, color);
        }
        let strikes = if format.double_strike { 2 } else { usize::from(format.strike || p.span.deleted) };
        let thick = size(p.metrics.strike_size).max(Length::pt(0.4));
        for n in 0..strikes {
            let top = baseline - size(p.metrics.strike_height) + thick * (2 * n as i64) - thick * (strikes as i64 - 1);
            push(&mut line.decos, Rect::new(p.left, top, p.width, thick), ink, false);
        }
    }
}

fn underline_line(out: &mut Vec<Deco>, style: UnderlineStyle, left: Length, width: Length, top: Length, thick: Length, color: Color) {
    let (dash, gap) = match style {
        UnderlineStyle::Dotted => (thick, thick),
        UnderlineStyle::Dashed => (thick * 4, thick * 2),
        UnderlineStyle::LongDash => (thick * 8, thick * 3),
        UnderlineStyle::DotDash | UnderlineStyle::DotDotDash => (thick * 4, thick),
        UnderlineStyle::Wave => (thick * 2, Length::ZERO),
        _ => (width, Length::ZERO),
    };
    let height = if style == UnderlineStyle::Thick { thick * 2 } else { thick };
    let (mut x, mut n) = (left, 0);
    while x < left + width && n < 2000 {
        let w = dash.min(left + width - x);
        // A wave is drawn as steps up and down.
        let y = if style == UnderlineStyle::Wave && n % 2 == 1 { top + thick } else { top };
        push(out, Rect::new(x, y, w, height), color, false);
        if style == UnderlineStyle::Double {
            push(out, Rect::new(x, y + thick * 2, w, height), color, false);
        }
        x += (dash + gap).max(Length(1));
        n += 1;
    }
}

/// Joins a rectangle to the previous one when they continue each other.
fn push(out: &mut Vec<Deco>, area: Rect, color: Color, behind: bool) {
    let joins = |d: &&mut Deco| {
        d.color == color
            && d.behind == behind
            && d.area.origin.y == area.origin.y
            && d.area.size.height == area.size.height
            && d.area.right() == area.origin.x
    };
    match out.iter_mut().rev().take(3).find(joins) {
        Some(last) => last.area.size.width += area.size.width,
        None => out.push(Deco { area, color, behind }),
    }
}
