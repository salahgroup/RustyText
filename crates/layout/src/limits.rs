//! Lengths read from a file are brought back into a sane range before any arithmetic.

use rt_core::{Insets, Length, Size};
use rt_document::{Borders, Drawing, PageSetup, ParaFormat};

/// Twice the largest page a word processor offers.
const MAX: Length = Length(14_400 * Length::PER_POINT);

pub(crate) fn length(v: Length) -> Length {
    Length(v.0.clamp(-MAX.0, MAX.0))
}

/// A length that cannot be negative.
pub(crate) fn size(v: Length) -> Length {
    Length(v.0.clamp(0, MAX.0))
}

pub(crate) fn insets(v: Insets) -> Insets {
    Insets { top: size(v.top), right: size(v.right), bottom: size(v.bottom), left: size(v.left) }
}

pub(crate) fn borders(v: &mut Borders) {
    let sides = [&mut v.top, &mut v.end, &mut v.bottom, &mut v.start, &mut v.inside_horizontal, &mut v.inside_vertical];
    for border in sides.into_iter().flatten() {
        (border.width, border.padding) = (size(border.width), size(border.padding));
    }
}

pub(crate) fn paragraph(f: &mut ParaFormat) {
    for v in [&mut f.indent_start, &mut f.indent_end, &mut f.indent_first] {
        *v = length(*v);
    }
    (f.space_before, f.space_after) = (size(f.space_before), size(f.space_after));
    f.line_spacing = match f.line_spacing {
        rt_document::LineSpacing::Proportional(p) if !p.is_finite() => rt_document::LineSpacing::Proportional(1.0),
        rt_document::LineSpacing::AtLeast(h) => rt_document::LineSpacing::AtLeast(size(h)),
        rt_document::LineSpacing::Exact(h) => rt_document::LineSpacing::Exact(size(h)),
        other => other,
    };
    f.tabs.truncate(256);
    f.tabs.iter_mut().for_each(|t| t.position = length(t.position));
    if let Some(cap) = &mut f.drop_cap {
        cap.distance = size(cap.distance);
    }
    borders(&mut f.borders);
}

pub(crate) fn page(setup: &PageSetup) -> PageSetup {
    let mut s = setup.clone();
    s.size = Size::new(size(s.size.width), size(s.size.height));
    s.margins = insets(s.margins);
    (s.gutter, s.header_distance, s.footer_distance) = (size(s.gutter), size(s.header_distance), size(s.footer_distance));
    s.columns.gap = size(s.columns.gap);
    s.columns.widths.truncate(45);
    s.columns.widths.iter_mut().for_each(|w| *w = (size(w.0), size(w.1)));
    s
}

pub(crate) fn drawing(d: &Drawing) -> Drawing {
    let mut d = d.clone();
    d.size = Size::new(size(d.size.width), size(d.size.height));
    if !d.rotation.is_finite() {
        d.rotation = 0.0;
    }
    if let rt_document::Anchor::Floating { horizontal, vertical, distance, .. } = &mut d.anchor {
        if let rt_document::HorizontalAlign::Offset(o) = &mut horizontal.1 {
            *o = length(*o);
        }
        if let rt_document::VerticalAlign::Offset(o) = &mut vertical.1 {
            *o = length(*o);
        }
        *distance = insets(*distance);
    }
    d
}
