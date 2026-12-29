//! DrawingML in a word document: `wp:inline` and `wp:anchor` around pictures, shapes and groups.

use super::Reader;
use crate::drawingml::{self, fill_color, parse_color};
use crate::names::{self, variant};
use crate::values::{emu, int, number, on, share};
use crate::xml::Element;
use rt_core::{Color, Insets, Length, NodeId, Point, Result, Size};
use rt_document::{
    Anchor, Crop, Drawing, DrawingKind, HorizontalAlign, HorizontalFrom, Media, MediaId, Shape, ShapeKind, VerticalAlign, VerticalFrom,
    Wrap,
};
use std::sync::Arc;

const MAX_GROUP: usize = 500;

pub(super) fn mime_of(name: &str) -> &'static str {
    match name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("bmp") => "image/bmp",
        Some("tif" | "tiff") => "image/tiff",
        Some("svg") => "image/svg+xml",
        Some("emf") => "image/x-emf",
        Some("wmf") => "image/x-wmf",
        Some("webp") => "image/webp",
        _ => "application/octet-stream",
    }
}

pub(super) fn empty_drawing(kind: DrawingKind) -> Drawing {
    Drawing {
        id: NodeId::new(),
        kind,
        size: Size::default(),
        anchor: Anchor::Inline,
        rotation: 0.0,
        flip_horizontal: false,
        flip_vertical: false,
        border: None,
        name: String::new(),
        description: String::new(),
    }
}

fn distances(e: &Element) -> Insets {
    let side = |k| e.attr(k).and_then(emu).unwrap_or(Length::ZERO);
    Insets { top: side("distT"), right: side("distR"), bottom: side("distB"), left: side("distL") }
}

fn position(e: &Element) -> (Option<&str>, Option<Length>, Option<&str>) {
    // Word 2010 writes percentages inside `mc:AlternateContent`, with the offset as fallback.
    let holder = e.child("mc:AlternateContent").and_then(super::alternate).unwrap_or(e);
    let offset = holder.child("wp:posOffset").map(Element::text).and_then(|t| emu(&t));
    let align = holder.child("wp:align").map(|a| {
        a.children.iter().find_map(|n| match n {
            crate::xml::Node::Text(t) => Some(t.as_str()),
            crate::xml::Node::Element(_) => None,
        })
    });
    (e.attr("relativeFrom"), offset, align.flatten())
}

fn floating(e: &Element) -> Anchor {
    let flag = |k| e.attr(k).is_some_and(|v| on(Some(v)));
    let h = e.child("wp:positionH").map(position).unwrap_or_default();
    let v = e.child("wp:positionV").map(position).unwrap_or_default();
    let h_from = h.0.and_then(|f| variant(names::HORIZONTAL_FROM, f)).unwrap_or(match h.0 {
        Some("leftMargin" | "rightMargin" | "insideMargin" | "outsideMargin") => HorizontalFrom::Margin,
        _ => HorizontalFrom::Column,
    });
    let v_from = v.0.and_then(|f| variant(names::VERTICAL_FROM, f)).unwrap_or(match v.0 {
        Some("topMargin" | "bottomMargin" | "insideMargin" | "outsideMargin") => VerticalFrom::Margin,
        _ => VerticalFrom::Paragraph,
    });
    let h_at = h.2.and_then(|a| variant(names::HORIZONTAL_ALIGN, a));
    let v_at = v.2.and_then(|a| variant(names::VERTICAL_ALIGN, a));
    let wrap = e.elements().find_map(|w| match w.name.as_str() {
        "wp:wrapSquare" => Some(Wrap::Square),
        "wp:wrapTight" | "wp:wrapThrough" => Some(Wrap::Tight),
        "wp:wrapTopAndBottom" => Some(Wrap::TopAndBottom),
        "wp:wrapNone" => Some(Wrap::None),
        _ => None,
    });
    Anchor::Floating {
        horizontal: (h_from, h_at.unwrap_or(HorizontalAlign::Offset(h.1.unwrap_or_default()))),
        vertical: (v_from, v_at.unwrap_or(VerticalAlign::Offset(v.1.unwrap_or_default()))),
        wrap: wrap.unwrap_or(Wrap::None),
        distance: distances(e),
        behind_text: flag("behindDoc"),
        z: e.attr("relativeHeight").and_then(int).map_or(0, |v| v.clamp(0, i64::from(i32::MAX)) as i32),
    }
}

/// Position of an `a:xfrm` and its size.
fn transform(properties: Option<&Element>, drawing: &mut Drawing) -> Point {
    let Some(x) = properties.and_then(|p| p.child("a:xfrm")) else { return Point::default() };
    let flag = |k| x.attr(k).is_some_and(|v| on(Some(v)));
    drawing.rotation = x.attr("rot").and_then(number).map_or(0.0, |v| v / 60_000.0);
    (drawing.flip_horizontal, drawing.flip_vertical) = (flag("flipH"), flag("flipV"));
    let pair = |name, a, b| {
        let e = x.child(name)?;
        Some((e.attr(a).and_then(emu)?, e.attr(b).and_then(emu)?))
    };
    if let Some((w, h)) = pair("a:ext", "cx", "cy") {
        drawing.size = Size::new(w, h);
    }
    pair("a:off", "x", "y").map_or(Point::default(), |(x, y)| Point::new(x, y))
}

fn names_of(properties: Option<&Element>, drawing: &mut Drawing) {
    if let Some(p) = properties {
        drawing.name = p.attr("name").unwrap_or_default().into();
        drawing.description = p.attr("descr").unwrap_or_default().into();
    }
}

impl Reader<'_> {
    /// Stores an embedded picture and gives its identifier.
    pub(super) fn image(&mut self, rel_id: &str) -> Option<MediaId> {
        let rel = self.rels.get(rel_id).filter(|r| !r.external)?;
        let id = MediaId(rel.target.clone());
        if !self.media.contains_key(&id) {
            let bytes = self.package.parts.get(&rel.target)?.clone();
            let declared = self.package.content_type(&rel.target);
            let mime = if declared.starts_with("image/") { declared } else { mime_of(&rel.target) };
            self.media.insert(id.clone(), Arc::new(Media { mime: mime.into(), bytes }));
        }
        Some(id)
    }

    fn picture_of(&mut self, pic: &Element) -> Option<Drawing> {
        let fill = pic.child("pic:blipFill")?;
        let blip = fill.child("a:blip")?;
        let media = self.image(blip.attr("r:embed")?)?;
        let side = |k| fill.child("a:srcRect").and_then(|r| r.attr(k)).and_then(|v| share(v, 100_000.0)).unwrap_or(0.0);
        let crop = Crop { top: side("t"), right: side("r"), bottom: side("b"), left: side("l") };
        let alpha = blip.child("a:alphaModFix").and_then(|a| a.attr("amt")).and_then(|v| share(v, 100_000.0));
        let mut drawing = empty_drawing(DrawingKind::Image { media, crop, opacity: alpha.unwrap_or(1.0) });
        let properties = pic.child("pic:spPr");
        drawing.border = properties.and_then(|p| p.child("a:ln")).and_then(|l| drawingml::line_of(l, &self.theme));
        Some(drawing)
    }

    /// Fill and outline given by the shape itself, or by its theme style.
    fn paint(&mut self, shape: &Element, properties: &Element) -> (Option<Color>, Option<rt_document::Border>) {
        let style = shape.child("wps:style");
        let referenced = |name| {
            let r = style?.child(name)?;
            let used = r.attr("idx") != Some("0");
            r.elements().find_map(|c| parse_color(c, &self.theme)).filter(|_| used)
        };
        let fill = match properties.child("a:noFill") {
            Some(_) => None,
            None => fill_color(properties, &self.theme).or_else(|| referenced("a:fillRef")),
        };
        let border = match properties.child("a:ln") {
            Some(ln) if ln.child("a:noFill").is_some() => None,
            Some(ln) => drawingml::line_of(ln, &self.theme),
            None => referenced("a:lnRef").map(|color| rt_document::Border {
                style: rt_document::BorderStyle::Single,
                width: Length(12_700),
                color: Some(color),
                padding: Length::ZERO,
            }),
        };
        (fill, border)
    }

    fn shape(&mut self, shape: &Element) -> Result<Option<Drawing>> {
        let Some(properties) = shape.child("wps:spPr") else { return Ok(None) };
        let (fill, border) = self.paint(shape, properties);
        let kind = drawingml::shape_kind(properties);
        let text = shape.path(&["wps:txbx", "w:txbxContent"]);
        let blocks = match text {
            Some(content) => self.text_box(content)?,
            None => Vec::new(),
        };
        let kind = if shape.path(&["wps:cNvSpPr"]).is_some_and(|c| c.attr("txBox").is_some_and(|v| on(Some(v))))
            && kind == ShapeKind::Rectangle
            && !blocks.is_empty()
        {
            let body = shape.child("wps:bodyPr");
            let inset = |k, d: i64| body.and_then(|b| b.attr(k)).and_then(emu).unwrap_or(Length(d));
            let padding = Insets {
                top: inset("tIns", 45_720),
                right: inset("rIns", 91_440),
                bottom: inset("bIns", 45_720),
                left: inset("lIns", 91_440),
            };
            DrawingKind::TextFrame { blocks, padding, fill }
        } else {
            DrawingKind::Shape(Shape { kind, fill, blocks })
        };
        let mut drawing = empty_drawing(kind);
        drawing.border = border;
        Ok(Some(drawing))
    }

    pub(super) fn text_box(&mut self, content: &Element) -> Result<Vec<Arc<rt_document::Block>>> {
        if self.depth >= 16 {
            return Err(rt_core::Error::TooLarge("text boxes nested too deeply".into()));
        }
        self.depth += 1;
        let blocks = self.inside(None, content, |r| r.container(content));
        self.depth -= 1;
        blocks
    }

    /// One graphical object: a picture, a shape or a group of them.
    fn object(&mut self, e: &Element) -> Result<Option<(Point, Drawing)>> {
        let (mut drawing, properties) = match e.name.as_str() {
            "pic:pic" => {
                let Some(d) = self.picture_of(e) else { return Ok(None) };
                (d, e.child("pic:spPr"))
            }
            "wps:wsp" => {
                let Some(d) = self.shape(e)? else { return Ok(None) };
                (d, e.child("wps:spPr"))
            }
            "wpg:wgp" | "wpg:grpSp" => {
                let mut children = Vec::new();
                for child in e.elements().filter(|c| matches!(c.name.as_str(), "pic:pic" | "wps:wsp" | "wpg:grpSp")).take(MAX_GROUP) {
                    // A group with a child that cannot be shown is kept whole instead.
                    let Some(object) = self.object(child)? else { return Ok(None) };
                    children.push(object);
                }
                let properties = e.child("wpg:grpSpPr");
                scale_group(&mut children, properties);
                (empty_drawing(DrawingKind::Group(children)), properties)
            }
            _ => return Ok(None),
        };
        let offset = transform(properties, &mut drawing);
        names_of(e.path(&["pic:nvPicPr", "pic:cNvPr"]).or_else(|| e.child("wps:cNvPr")), &mut drawing);
        Ok(Some((offset, drawing)))
    }

    /// `None` when the drawing holds something the model has no kind for, such as a chart.
    pub(super) fn drawing(&mut self, e: &Element) -> Result<Option<Drawing>> {
        let Some(frame) = e.elements().find(|c| matches!(c.name.as_str(), "wp:inline" | "wp:anchor")) else { return Ok(None) };
        let Some(data) = frame.path(&["a:graphic", "a:graphicData"]) else { return Ok(None) };
        let Some(content) = data.elements().next() else { return Ok(None) };
        let Some((_, mut drawing)) = self.object(content)? else { return Ok(None) };
        let extent = frame.child("wp:extent");
        let side = |k| extent.and_then(|x| x.attr(k)).and_then(emu);
        if let (Some(w), Some(h)) = (side("cx"), side("cy")) {
            drawing.size = Size::new(w, h);
        }
        names_of(frame.child("wp:docPr"), &mut drawing);
        if frame.name == "wp:anchor" {
            drawing.anchor = floating(frame);
        }
        Ok(Some(drawing))
    }
}

/// Brings the children of a group from its inner coordinates to lengths relative to its corner.
fn scale_group(children: &mut [(Point, Drawing)], properties: Option<&Element>) {
    let Some(x) = properties.and_then(|p| p.child("a:xfrm")) else { return };
    let pair = |name: &str, a, b| {
        let e = x.child(name)?;
        Some((e.attr(a).and_then(emu)?.0 as f64, e.attr(b).and_then(emu)?.0 as f64))
    };
    let origin = pair("a:chOff", "x", "y").unwrap_or_default();
    let ratio = match (pair("a:ext", "cx", "cy"), pair("a:chExt", "cx", "cy")) {
        (Some(outer), Some(inner)) if inner.0 > 0.0 && inner.1 > 0.0 => (outer.0 / inner.0, outer.1 / inner.1),
        _ => (1.0, 1.0),
    };
    let fit = |v: f64| Length(v.clamp(-1e13, 1e13).round() as i64);
    for (at, child) in children {
        *at = Point::new(fit((at.x.0 as f64 - origin.0) * ratio.0), fit((at.y.0 as f64 - origin.1) * ratio.1));
        child.size = Size::new(fit(child.size.width.0 as f64 * ratio.0), fit(child.size.height.0 as f64 * ratio.1));
    }
}
