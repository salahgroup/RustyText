//! VML, the drawing language of older files and of fallbacks.

use super::Reader;
use super::drawing::empty_drawing;
use crate::values::{hex, measure, number};
use crate::xml::Element;
use rt_core::{Color, Insets, Length, Result, Size};
use rt_document::{
    Anchor, Border, BorderStyle, Crop, Drawing, DrawingKind, HorizontalAlign, HorizontalFrom, Shape, ShapeKind, VerticalAlign,
    VerticalFrom, Wrap,
};

/// The CSS-like `style` attribute of a VML shape.
struct Style<'a>(&'a str);

impl<'a> Style<'a> {
    fn get(&self, key: &str) -> Option<&'a str> {
        self.0.split(';').filter_map(|p| p.split_once(':')).find(|(k, _)| k.trim() == key).map(|(_, v)| v.trim())
    }
    /// VML lengths are in EMU when bare.
    fn length(&self, key: &str) -> Option<Length> {
        self.get(key).and_then(|v| v.strip_suffix("px").and_then(number).map(Length::px).or_else(|| measure(v, 1)))
    }
}

fn anchor(style: &Style) -> Anchor {
    if style.get("position") != Some("absolute") {
        return Anchor::Inline;
    }
    let offset = |k| style.length(k).unwrap_or(Length::ZERO);
    let horizontal = match style.get("mso-position-horizontal-relative") {
        Some("page") => HorizontalFrom::Page,
        Some("margin") => HorizontalFrom::Margin,
        Some("char") => HorizontalFrom::Character,
        _ => HorizontalFrom::Column,
    };
    let vertical = match style.get("mso-position-vertical-relative") {
        Some("page") => VerticalFrom::Page,
        Some("margin") => VerticalFrom::Margin,
        Some("line") => VerticalFrom::Line,
        _ => VerticalFrom::Paragraph,
    };
    let h_align = style.get("mso-position-horizontal").and_then(|v| crate::names::variant(crate::names::HORIZONTAL_ALIGN, v));
    let v_align = style.get("mso-position-vertical").and_then(|v| crate::names::variant(crate::names::VERTICAL_ALIGN, v));
    let z = style.get("z-index").and_then(number).unwrap_or(0.0).clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32;
    Anchor::Floating {
        horizontal: (horizontal, h_align.unwrap_or(HorizontalAlign::Offset(offset("margin-left")))),
        vertical: (vertical, v_align.unwrap_or(VerticalAlign::Offset(offset("margin-top")))),
        wrap: Wrap::None,
        distance: Insets::default(),
        behind_text: z < 0,
        z: z.saturating_abs(),
    }
}

fn color(value: Option<&str>, default: Color) -> Color {
    match value {
        Some("black") => Color::BLACK,
        Some("white") => Color::WHITE,
        Some("red") => Color::rgb(255, 0, 0),
        Some(v) => hex(v).unwrap_or(default),
        None => default,
    }
}

fn outline(shape: &Element) -> Option<Border> {
    if shape.attr("stroked").is_some_and(|v| v.starts_with('f')) {
        return None;
    }
    let width = shape.attr("strokeweight").and_then(|v| measure(v, 1)).unwrap_or(Length(9525));
    let color = color(shape.attr("strokecolor"), Color::BLACK);
    Some(Border { style: BorderStyle::Single, width, color: Some(color), padding: Length::ZERO })
}

impl Reader<'_> {
    fn vml_shape(&mut self, shape: &Element) -> Result<Option<Drawing>> {
        // Word art has no equivalent: it stays as it is.
        if shape.child("v:textpath").is_some() {
            return Ok(None);
        }
        let fill = (!shape.attr("filled").is_some_and(|v| v.starts_with('f'))).then(|| color(shape.attr("fillcolor"), Color::WHITE));
        let mut drawing = if let Some(data) = shape.child("v:imagedata") {
            let Some(media) = data.attr("r:id").and_then(|id| self.image(id)) else { return Ok(None) };
            empty_drawing(DrawingKind::Image { media, crop: Crop::default(), opacity: 1.0 })
        } else if let Some(content) = shape.path(&["v:textbox", "w:txbxContent"]) {
            let side = Length(91_440);
            let padding = Insets { top: Length(45_720), right: side, bottom: Length(45_720), left: side };
            let blocks = self.text_box(content)?;
            let mut d = empty_drawing(DrawingKind::TextFrame { blocks, padding, fill });
            d.border = outline(shape);
            d
        } else {
            let kind = match shape.name.as_str() {
                "v:rect" => ShapeKind::Rectangle,
                "v:roundrect" => ShapeKind::RoundedRectangle { radius: 0.2 },
                "v:oval" => ShapeKind::Ellipse,
                "v:line" => ShapeKind::Line,
                _ => return Ok(None),
            };
            let mut d = empty_drawing(DrawingKind::Shape(Shape { kind, fill, blocks: Vec::new() }));
            d.border = outline(shape);
            d
        };
        let style = Style(shape.attr("style").unwrap_or_default());
        drawing.size = Size::new(style.length("width").unwrap_or_default(), style.length("height").unwrap_or_default());
        drawing.anchor = anchor(&style);
        drawing.rotation = style.get("rotation").and_then(number).unwrap_or(0.0);
        drawing.name = shape.attr("id").unwrap_or_default().into();
        drawing.description = shape.attr("alt").unwrap_or_default().into();
        Ok(Some(drawing))
    }

    /// The single shape of a `w:pict`; groups and anything richer are kept as XML.
    pub(super) fn vml(&mut self, e: &Element) -> Result<Option<Drawing>> {
        let mut shapes = e.elements().filter(|c| c.name != "v:shapetype");
        match (shapes.next(), shapes.next()) {
            (Some(shape), None) if shape.name.starts_with("v:") && shape.name != "v:group" => self.vml_shape(shape),
            _ => Ok(None),
        }
    }
}
