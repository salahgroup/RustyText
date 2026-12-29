//! `w:drawing` for pictures, shapes, text frames and groups.

use super::{OFFICE, Writer};
use crate::drawingml::shape_properties;
use crate::names::{HORIZONTAL_ALIGN, HORIZONTAL_FROM, VERTICAL_ALIGN, VERTICAL_FROM, name};
use crate::xml::{Element, namespace_uri};
use rt_core::{Color, Insets, Length, Point, Result};
use rt_document::{Anchor, Block, Drawing, DrawingKind, HorizontalAlign, ShapeKind, VerticalAlign, Wrap};
use std::sync::Arc;

/// An element whose only content is a number or a word.
fn leaf(element: &str, text: impl ToString) -> Element {
    Element::new(element).text_node(text.to_string())
}

fn extent(element: &str, drawing: &Drawing) -> Element {
    Element::new(element).with("cx", drawing.size.width.0.max(0)).with("cy", drawing.size.height.0.max(0))
}

fn transform(drawing: &Drawing, at: Point) -> Element {
    let mut e = Element::new("a:xfrm");
    if drawing.rotation != 0.0 {
        e = e.with("rot", (drawing.rotation * 60_000.0).round() as i64);
    }
    if drawing.flip_horizontal {
        e = e.with("flipH", 1);
    }
    if drawing.flip_vertical {
        e = e.with("flipV", 1);
    }
    e.push(Element::new("a:off").with("x", at.x.0).with("y", at.y.0));
    e.push(extent("a:ext", drawing));
    e
}

fn identity(element: &str, id: u32, drawing: &Drawing) -> Element {
    let e = Element::new(element).with("id", id).with("name", &drawing.name);
    if drawing.description.is_empty() { e } else { e.with("descr", &drawing.description) }
}

fn body_properties(padding: Option<&Insets>) -> Element {
    let mut e = Element::new("wps:bodyPr");
    if let Some(p) = padding {
        for (key, value) in [("lIns", p.left), ("tIns", p.top), ("rIns", p.right), ("bIns", p.bottom)] {
            e = e.with(key, value.0);
        }
    }
    e
}

fn position(element: &str, from: &str, align: Option<&str>, offset: Length) -> Element {
    let child = match align {
        Some(a) => leaf("wp:align", a),
        None => leaf("wp:posOffset", offset.0),
    };
    Element::new(element).with("relativeFrom", from).child_el(child)
}

fn wrap_element(wrap: Wrap) -> Element {
    match wrap {
        Wrap::None => Element::new("wp:wrapNone"),
        Wrap::Square => Element::new("wp:wrapSquare").with("wrapText", "bothSides"),
        Wrap::TopAndBottom => Element::new("wp:wrapTopAndBottom"),
        Wrap::Tight => {
            let mut polygon = Element::new("wp:wrapPolygon").with("edited", 0);
            for (i, (x, y)) in [(0, 0), (0, 21600), (21600, 21600), (21600, 0), (0, 0)].into_iter().enumerate() {
                polygon.push(Element::new(if i == 0 { "wp:start" } else { "wp:lineTo" }).with("x", x).with("y", y));
            }
            Element::new("wp:wrapTight").with("wrapText", "bothSides").child_el(polygon)
        }
    }
}

/// `wp:inline` or `wp:anchor` around a graphic.
fn frame(drawing: &Drawing, id: u32, graphic: Element) -> Element {
    let non_visual = Element::new("wp:cNvGraphicFramePr");
    let Anchor::Floating { horizontal, vertical, wrap, distance, behind_text, z } = &drawing.anchor else {
        let mut e = Element::new("wp:inline").with("distT", 0).with("distB", 0).with("distL", 0).with("distR", 0);
        e.push(extent("wp:extent", drawing));
        e.push(identity("wp:docPr", id, drawing));
        e.push(non_visual);
        e.push(graphic);
        return e;
    };
    let mut e = Element::new("wp:anchor");
    for (key, value) in [("distT", distance.top), ("distB", distance.bottom), ("distL", distance.left), ("distR", distance.right)] {
        e = e.with(key, value.0.clamp(0, i64::from(u32::MAX)));
    }
    let mut e = e
        .with("simplePos", 0)
        .with("relativeHeight", (*z).max(0))
        .with("behindDoc", u8::from(*behind_text))
        .with("locked", 0)
        .with("layoutInCell", 1)
        .with("allowOverlap", 1);
    e.push(Element::new("wp:simplePos").with("x", 0).with("y", 0));
    let (h, h_at) = match horizontal.1 {
        HorizontalAlign::Offset(o) => (None, o),
        other => (name(HORIZONTAL_ALIGN, &other), Length::ZERO),
    };
    let (v, v_at) = match vertical.1 {
        VerticalAlign::Offset(o) => (None, o),
        other => (name(VERTICAL_ALIGN, &other), Length::ZERO),
    };
    e.push(position("wp:positionH", name(HORIZONTAL_FROM, &horizontal.0).unwrap_or("column"), h, h_at));
    e.push(position("wp:positionV", name(VERTICAL_FROM, &vertical.0).unwrap_or("paragraph"), v, v_at));
    e.push(extent("wp:extent", drawing));
    e.push(wrap_element(*wrap));
    e.push(identity("wp:docPr", id, drawing));
    e.push(non_visual);
    e.push(graphic);
    e
}

impl Writer<'_> {
    fn picture(&mut self, drawing: &Drawing, at: Point) -> Option<Element> {
        let DrawingKind::Image { media, crop, opacity } = &drawing.kind else { return None };
        let part = self.image_part(media)?;
        let rel = self.relate(&format!("{OFFICE}image"), &part, false);
        let id = self.next_id();
        let mut blip = Element::new("a:blip").with("r:embed", rel);
        if *opacity < 1.0 {
            blip.push(Element::new("a:alphaModFix").with("amt", (opacity.max(0.0) * 100_000.0).round()));
        }
        let mut fill = Element::new("pic:blipFill").child_el(blip);
        let share = |v: f64| (v * 100_000.0).round() as i64;
        let sides = [("l", crop.left), ("t", crop.top), ("r", crop.right), ("b", crop.bottom)];
        if sides.iter().any(|s| s.1 != 0.0) {
            fill.push(sides.iter().fold(Element::new("a:srcRect"), |e, (k, v)| e.with(k, share(*v))));
        }
        fill.push(Element::new("a:stretch").child_el(Element::new("a:fillRect")));
        let mut properties = Element::new("pic:spPr").child_el(transform(drawing, at));
        let mut shape = shape_properties(&ShapeKind::Rectangle, None, drawing.border.as_ref()).into_iter();
        properties.children.extend(shape.next().map(crate::xml::Node::Element));
        if drawing.border.is_some() {
            shape.skip(1).for_each(|c| properties.push(c));
        }
        let non_visual = Element::new("pic:nvPicPr").child_el(identity("pic:cNvPr", id, drawing)).child_el(Element::new("pic:cNvPicPr"));
        Some(Element::new("pic:pic").child_el(non_visual).child_el(fill).child_el(properties))
    }

    /// A shape, or a text frame which is a shape flagged as a text box.
    fn shape(&mut self, drawing: &Drawing, at: Point) -> Result<Element> {
        let (kind, fill, blocks, padding): (&ShapeKind, Option<Color>, &[Arc<Block>], Option<&Insets>) = match &drawing.kind {
            DrawingKind::Shape(s) => (&s.kind, s.fill, &s.blocks, None),
            DrawingKind::TextFrame { blocks, padding, fill } => (&ShapeKind::Rectangle, *fill, blocks, Some(padding)),
            _ => (&ShapeKind::Rectangle, None, &[], None),
        };
        let id = self.next_id();
        let mut e = Element::new("wps:wsp").child_el(identity("wps:cNvPr", id, drawing));
        let mut non_visual = Element::new("wps:cNvSpPr");
        if padding.is_some() {
            non_visual = non_visual.with("txBox", 1);
        }
        e.push(non_visual);
        let mut properties = Element::new("wps:spPr").child_el(transform(drawing, at));
        shape_properties(kind, fill, drawing.border.as_ref()).into_iter().for_each(|c| properties.push(c));
        e.push(properties);
        if !blocks.is_empty() {
            let mut content = Element::new("w:txbxContent");
            self.blocks(blocks, None)?.into_iter().for_each(|b| content.push(b));
            e.push(Element::new("wps:txbx").child_el(content));
        }
        e.push(body_properties(padding));
        Ok(e)
    }

    fn group(&mut self, element: &str, drawing: &Drawing, children: &[(Point, Drawing)], at: Point) -> Result<Element> {
        let mut xfrm = transform(drawing, at);
        xfrm.push(Element::new("a:chOff").with("x", 0).with("y", 0));
        xfrm.push(extent("a:chExt", drawing));
        let mut e = Element::new(element);
        if element == "wpg:grpSp" {
            let id = self.next_id();
            e.push(identity("wpg:cNvPr", id, drawing));
        }
        e.push(Element::new("wpg:cNvGrpSpPr"));
        e.push(Element::new("wpg:grpSpPr").child_el(xfrm));
        for (offset, child) in children {
            if let Some(object) = self.object(child, *offset, "wpg:grpSp")? {
                e.push(object);
            }
        }
        Ok(e)
    }

    /// `None` when the picture of an image is missing from the document.
    fn object(&mut self, drawing: &Drawing, at: Point, group: &str) -> Result<Option<Element>> {
        Ok(match &drawing.kind {
            DrawingKind::Image { .. } => self.picture(drawing, at),
            DrawingKind::Group(children) => Some(self.group(group, drawing, children, at)?),
            _ => Some(self.shape(drawing, at)?),
        })
    }

    /// The content of a run holding a drawing.
    pub(super) fn drawing(&mut self, drawing: &Drawing) -> Result<Option<Element>> {
        let id = self.next_id();
        let Some(object) = self.object(drawing, Point::default(), "wpg:wgp")? else { return Ok(None) };
        let (prefix, extension) = match drawing.kind {
            DrawingKind::Image { .. } => ("pic", None),
            DrawingKind::Group(_) => ("wpg", Some("wpg")),
            _ => ("wps", Some("wps")),
        };
        let uri = namespace_uri(prefix).unwrap_or_default();
        let data = Element::new("a:graphicData").with("uri", uri).child_el(object);
        let graphic = Element::new("a:graphic").child_el(data);
        let element = Element::new("w:drawing").child_el(frame(drawing, id, graphic));
        Ok(Some(match extension {
            None => element,
            Some(requires) => {
                Element::new("mc:AlternateContent").child_el(Element::new("mc:Choice").with("Requires", requires).child_el(element))
            }
        }))
    }
}
