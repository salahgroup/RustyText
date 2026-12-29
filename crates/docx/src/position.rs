//! `w:tblpPr`, the place of a floating table.

use crate::names::{HORIZONTAL_ALIGN, HORIZONTAL_FROM, VERTICAL_ALIGN, VERTICAL_FROM, name, variant};
use crate::values::twips;
use crate::xml::Element;
use rt_core::{Insets, Length};
use rt_document::{HorizontalAlign, HorizontalFrom, TablePosition, VerticalAlign, VerticalFrom};

/// What Word means when an anchor is not written: the column across, the margin down.
pub(crate) fn read(e: &Element) -> TablePosition {
    let length = |k| e.attr(k).and_then(twips).unwrap_or(Length::ZERO);
    let horizontal = match e.attr("w:horzAnchor") {
        Some("page") => HorizontalFrom::Page,
        Some("margin") => HorizontalFrom::Margin,
        _ => HorizontalFrom::Column,
    };
    let vertical = match e.attr("w:vertAnchor") {
        Some("page") => VerticalFrom::Page,
        Some("text") => VerticalFrom::Paragraph,
        _ => VerticalFrom::Margin,
    };
    let across = e.attr("w:tblpXSpec").and_then(|v| variant(HORIZONTAL_ALIGN, v));
    let down = e.attr("w:tblpYSpec").and_then(|v| variant(VERTICAL_ALIGN, v));
    TablePosition {
        horizontal: (horizontal, across.unwrap_or_else(|| HorizontalAlign::Offset(length("w:tblpX")))),
        vertical: (vertical, down.unwrap_or_else(|| VerticalAlign::Offset(length("w:tblpY")))),
        distance: Insets {
            top: length("w:topFromText"),
            right: length("w:rightFromText"),
            bottom: length("w:bottomFromText"),
            left: length("w:leftFromText"),
        },
    }
}

pub(crate) fn write(position: &TablePosition) -> Element {
    let distance = &position.distance;
    let mut e = Element::new("w:tblpPr");
    for (key, value) in [
        ("w:leftFromText", distance.left),
        ("w:rightFromText", distance.right),
        ("w:topFromText", distance.top),
        ("w:bottomFromText", distance.bottom),
    ] {
        e = e.with(key, value.to_twips().max(0));
    }
    let (from, at) = position.vertical;
    let vertical = match from {
        VerticalFrom::Paragraph | VerticalFrom::Line => "text",
        other => name(VERTICAL_FROM, &other).unwrap_or("margin"),
    };
    e = e.with("w:vertAnchor", vertical);
    let (from, across) = position.horizontal;
    let horizontal = match from {
        HorizontalFrom::Column | HorizontalFrom::Character => "text",
        other => name(HORIZONTAL_FROM, &other).unwrap_or("margin"),
    };
    e = e.with("w:horzAnchor", horizontal);
    e = match across {
        HorizontalAlign::Offset(x) => e.with("w:tblpX", x.to_twips()),
        other => e.with("w:tblpXSpec", name(HORIZONTAL_ALIGN, &other).unwrap_or("left")),
    };
    match at {
        VerticalAlign::Offset(y) => e.with("w:tblpY", y.to_twips()),
        other => e.with("w:tblpYSpec", name(VERTICAL_ALIGN, &other).unwrap_or("top")),
    }
}
