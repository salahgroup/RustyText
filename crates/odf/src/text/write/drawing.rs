//! Frames, pictures and shapes.

use super::paragraph::MAX_STORIES;
use super::{Kind, Writer};
use crate::common::borders;
use crate::common::units::{color, length, number, percent};
use crate::common::xml::Element;
use crate::text::image;
use base64::Engine;
use rt_core::{Color, Length, Point, Size};
use rt_document::{
    Anchor, Border, BorderStyle, Crop, Drawing, DrawingKind, HorizontalAlign, HorizontalFrom, MediaId, Shape, ShapeKind, VerticalAlign,
    VerticalFrom, Wrap,
};

fn position(anchor: &Anchor) -> Point {
    let Anchor::Floating { horizontal, vertical, .. } = anchor else { return Point::default() };
    let x = if let HorizontalAlign::Offset(x) = horizontal.1 { x } else { Length::ZERO };
    let y = if let VerticalAlign::Offset(y) = vertical.1 { y } else { Length::ZERO };
    Point::new(x, y)
}

/// Where the drawing goes: its anchor attributes, and the properties that place it.
fn anchor(e: &mut Element, g: &mut Element, anchor: &Anchor) {
    let Anchor::Floating { horizontal, vertical, wrap, distance, behind_text, z } = anchor else {
        e.set("text:anchor-type", "as-char");
        g.set("style:vertical-pos", "top");
        g.set("style:vertical-rel", "baseline");
        return;
    };
    let in_line = horizontal.0 == HorizontalFrom::Character || vertical.0 == VerticalFrom::Line;
    e.set("text:anchor-type", if in_line { "char" } else { "paragraph" });
    e.set("draw:z-index", z.to_string());
    let rel = match horizontal.0 {
        HorizontalFrom::Page => "page",
        HorizontalFrom::Margin => "page-content",
        HorizontalFrom::Column => "paragraph",
        HorizontalFrom::Character => "char",
    };
    let pos = match horizontal.1 {
        HorizontalAlign::Offset(_) => "from-left",
        HorizontalAlign::Left => "left",
        HorizontalAlign::Center => "center",
        HorizontalAlign::Right => "right",
        HorizontalAlign::Inside => "inside",
        HorizontalAlign::Outside => "outside",
    };
    g.set("style:horizontal-pos", pos);
    g.set("style:horizontal-rel", rel);
    let rel = match vertical.0 {
        VerticalFrom::Page => "page",
        VerticalFrom::Margin => "page-content",
        VerticalFrom::Paragraph => "paragraph",
        VerticalFrom::Line => "line",
    };
    let pos = match vertical.1 {
        VerticalAlign::Offset(_) => "from-top",
        VerticalAlign::Top => "top",
        VerticalAlign::Center => "middle",
        VerticalAlign::Bottom => "bottom",
    };
    g.set("style:vertical-pos", pos);
    g.set("style:vertical-rel", rel);
    let style = match wrap {
        Wrap::None => "run-through",
        Wrap::TopAndBottom => "none",
        Wrap::Square | Wrap::Tight => "parallel",
    };
    g.set("style:wrap", style);
    if *wrap == Wrap::Tight {
        g.set("style:wrap-contour", "true");
        g.set("style:wrap-contour-mode", "outside");
    }
    g.set("style:number-wrapped-paragraphs", "no-limit");
    g.set("style:run-through", if *behind_text { "background" } else { "foreground" });
    for (side, value) in [("top", distance.top), ("right", distance.right), ("bottom", distance.bottom), ("left", distance.left)] {
        g.set(&format!("fo:margin-{side}"), length(value))
    }
}

/// Position and turn; OpenDocument turns counterclockwise around the corner before moving.
fn place(e: &mut Element, corner: Point, size: Size, rotation: f64, floating: bool) {
    if rotation == 0.0 {
        if floating {
            e.set("svg:x", length(corner.x));
            e.set("svg:y", length(corner.y));
        }
        return;
    }
    let angle = -rotation.to_radians();
    let (sin, cos) = angle.sin_cos();
    let (w, h) = (size.width.0 as f64 / 2.0, size.height.0 as f64 / 2.0);
    let x = corner.x.0 as f64 + w - w * cos - h * sin;
    let y = corner.y.0 as f64 + h + w * sin - h * cos;
    let value = format!("rotate ({}) translate ({} {})", number(angle, 10), length(Length(x as i64)), length(Length(y as i64)));
    e.set("draw:transform", value);
}

fn fill(g: &mut Element, fill: Option<Color>) {
    match fill {
        Some(c) => {
            g.set("draw:fill", "solid");
            g.set("draw:fill-color", color(c));
            g.set("fo:background-color", color(c));
        }
        None => g.set("draw:fill", "none"),
    }
}

fn frame_border(g: &mut Element, border: Option<Border>) {
    match border {
        Some(_) => borders::SIDES.iter().for_each(|side| borders::write(g, side, border)),
        None => g.set("fo:border", "none"),
    }
}

fn stroke(g: &mut Element, border: Option<Border>) {
    let Some(b) = border else { return g.set("draw:stroke", "none") };
    let dashed = !matches!(b.style, BorderStyle::Single | BorderStyle::Double | BorderStyle::Thick);
    g.set(
        "draw:stroke",
        if b.style == BorderStyle::None {
            "none"
        } else if dashed {
            "dash"
        } else {
            "solid"
        },
    );
    g.set("svg:stroke-width", length(b.width));
    g.set("svg:stroke-color", color(b.color.unwrap_or(Color::BLACK)));
    if !matches!(b.style, BorderStyle::Single | BorderStyle::Dashed) || b.color.is_none() || b.padding != Length::ZERO {
        borders::write(g, "top", border)
    }
}

/// Lengths of the picture cut on each side, at its natural size.
fn clip(crop: Crop, picture: &[u8]) -> Option<String> {
    if crop == Crop::default() {
        return None;
    }
    let size = image::natural_size(picture)?;
    let cut = |total: Length, share: f64| length(total.scale(share));
    let parts = [cut(size.height, crop.top), cut(size.width, crop.right), cut(size.height, crop.bottom), cut(size.width, crop.left)];
    Some(format!("rect({})", parts.join(", ")))
}

/// Scales the coordinates of a path given in the unit square.
fn scale_path(path: &str, by: f64) -> String {
    let (mut out, mut command, mut index) = (String::new(), ' ', 0);
    for word in path.replace(',', " ").split_whitespace() {
        let mut rest = word;
        while let Some(c) = rest.chars().next() {
            if c.is_ascii_alphabetic() {
                (command, index) = (c, 0);
                out.push(c);
                out.push(' ');
                rest = &rest[1..];
                continue;
            }
            let end = rest.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(rest.len());
            let value = rest[..end].parse::<f64>().unwrap_or(0.0);
            // Arc radii and flags keep their place; only coordinates grow.
            let flag = command.eq_ignore_ascii_case(&'a') && matches!(index % 7, 2..=4);
            out.push_str(&number(if flag { value } else { value * by }, 3));
            out.push(' ');
            index += 1;
            rest = &rest[end..];
        }
    }
    out.trim_end().into()
}

impl Writer<'_> {
    pub(super) fn drawing(&mut self, d: &Drawing) -> Element {
        let floating = matches!(d.anchor, Anchor::Floating { .. });
        self.shape_at(d, position(&d.anchor), floating, false)
    }

    fn graphic_style(&mut self, parent: Option<&str>, properties: Element) -> String {
        let mut style = Element::new("style:style").with("style:family", "graphic").opt("style:parent-style-name", parent);
        style.push(properties);
        self.auto.intern("fr", style)
    }

    /// `inside` a group a drawing has a position but no anchor.
    fn shape_at(&mut self, d: &Drawing, corner: Point, positioned: bool, inside: bool) -> Element {
        let mut g = Element::new("style:graphic-properties");
        let mut e = Element::new(match &d.kind {
            DrawingKind::Image { .. } | DrawingKind::TextFrame { .. } => "draw:frame",
            DrawingKind::Group(_) => "draw:g",
            DrawingKind::Shape(s) => match s.kind {
                ShapeKind::Rectangle | ShapeKind::RoundedRectangle { .. } => "draw:rect",
                ShapeKind::Ellipse => "draw:ellipse",
                ShapeKind::Line | ShapeKind::Arrow => "draw:line",
                ShapeKind::Triangle => "draw:custom-shape",
                ShapeKind::Path(_) => "draw:path",
            },
        });
        if !d.name.is_empty() {
            e.set("draw:name", d.name.clone())
        }
        if !inside {
            anchor(&mut e, &mut g, &d.anchor)
        }
        let shift = self.doc.meta.custom.get(&format!("rt:inline-shift:{}", d.id.0)).and_then(|v| v.split_once(' '));
        if let Some((shift, from)) = shift.and_then(|(y, from)| Some((y.parse().ok()?, from))) {
            e.set("svg:y", length(Length(shift)));
            g.set("style:vertical-pos", "from-top");
            match from {
                "" => g.attrs.retain(|(key, _)| key != "style:vertical-rel"),
                from => g.set("style:vertical-rel", from),
            }
        }
        let line = matches!(&d.kind, DrawingKind::Shape(s) if matches!(s.kind, ShapeKind::Line | ShapeKind::Arrow));
        if !line && !matches!(d.kind, DrawingKind::Group(_)) {
            e.set("svg:width", length(d.size.width));
            // A text box grows with its text: its height is a minimum, set on the box.
            if !matches!(d.kind, DrawingKind::TextFrame { .. }) {
                e.set("svg:height", length(d.size.height));
            }
            place(&mut e, corner, d.size, d.rotation, positioned);
        }
        if !d.description.is_empty() {
            let mut desc = Element::new("svg:desc");
            desc.text_node(&d.description);
            e.push(desc)
        }
        match &d.kind {
            DrawingKind::Image { media, crop, opacity } => {
                frame_border(&mut g, d.border);
                if let Some(bytes) = self.doc.media.get(media)
                    && let Some(clip) = clip(*crop, &bytes.bytes)
                {
                    g.set("fo:clip", clip)
                }
                if *opacity != 1.0 {
                    g.set("draw:image-opacity", percent(*opacity))
                }
                if d.flip_horizontal {
                    g.set("style:mirror", "horizontal")
                }
                if d.flip_vertical {
                    g.set("rt:flip-vertical", "true")
                }
                let image = self.image(media);
                e.children.insert(0, crate::common::xml::Node::Element(image));
            }
            DrawingKind::TextFrame { blocks, padding, fill: background } => {
                frame_border(&mut g, d.border);
                fill(&mut g, *background);
                for (side, v) in [("top", padding.top), ("right", padding.right), ("bottom", padding.bottom), ("left", padding.left)] {
                    g.set(&format!("fo:padding-{side}"), length(v))
                }
                let mut text = Element::new("draw:text-box").with("fo:min-height", length(d.size.height));
                self.story(blocks, &mut text);
                e.children.insert(0, crate::common::xml::Node::Element(text));
            }
            DrawingKind::Group(children) => {
                for (at, child) in children {
                    if self.depth < MAX_STORIES {
                        self.depth += 1;
                        let child = self.shape_at(child, corner.offset(*at), true, true);
                        self.depth -= 1;
                        e.push(child)
                    }
                }
            }
            DrawingKind::Shape(shape) => self.geometry(d, shape, corner, &mut e, &mut g),
        }
        let parent = match d.kind {
            DrawingKind::Image { .. } => Some("Graphics"),
            DrawingKind::TextFrame { .. } => Some("Frame"),
            _ => None,
        };
        let style = self.graphic_style(parent, g);
        e.set("draw:style-name", style);
        e
    }

    fn geometry(&mut self, d: &Drawing, shape: &Shape, corner: Point, e: &mut Element, g: &mut Element) {
        if !shape.blocks.is_empty() {
            g.set("draw:textarea-horizontal-align", "center");
            g.set("draw:textarea-vertical-align", "middle");
        }
        stroke(g, d.border);
        fill(g, shape.fill);
        let mut geometry = None;
        match &shape.kind {
            ShapeKind::RoundedRectangle { radius } => {
                e.set("draw:corner-radius", length(d.size.width.min(d.size.height).scale(*radius)));
                e.set("rt:radius", radius.to_string())
            }
            ShapeKind::Line | ShapeKind::Arrow => {
                let (mut x1, mut x2) = (corner.x, corner.x + d.size.width);
                let (mut y1, mut y2) = (corner.y, corner.y + d.size.height);
                if d.flip_horizontal {
                    std::mem::swap(&mut x1, &mut x2)
                }
                if d.flip_vertical {
                    std::mem::swap(&mut y1, &mut y2)
                }
                for (name, v) in [("svg:x1", x1), ("svg:y1", y1), ("svg:x2", x2), ("svg:y2", y2)] {
                    e.set(name, length(v))
                }
                if shape.kind == ShapeKind::Arrow {
                    g.set("draw:marker-end", "Arrow");
                    g.set("draw:marker-end-width", "0.3cm")
                }
            }
            ShapeKind::Triangle => {
                geometry = Some(
                    Element::new("draw:enhanced-geometry")
                        .with("draw:type", "isosceles-triangle")
                        .with("svg:viewBox", "0 0 21600 21600")
                        .with("draw:enhanced-path", "M 10800 0 L 21600 21600 0 21600 Z N"),
                )
            }
            ShapeKind::Path(path) => {
                e.set("svg:viewBox", "0 0 10000 10000");
                e.set("svg:d", scale_path(path, 10_000.0));
                e.set("rt:path", path.clone())
            }
            ShapeKind::Rectangle | ShapeKind::Ellipse => {}
        }
        // Only a custom shape carries its mirroring.
        if let Some(mut geometry) = geometry {
            if d.flip_horizontal {
                geometry.set("draw:mirror-horizontal", "true")
            }
            if d.flip_vertical {
                geometry.set("draw:mirror-vertical", "true")
            }
            self.story_if_any(shape, e);
            e.push(geometry)
        } else {
            self.story_if_any(shape, e)
        }
    }

    fn story_if_any(&mut self, shape: &Shape, e: &mut Element) {
        if !shape.blocks.is_empty() {
            self.story(&shape.blocks, e)
        }
    }

    fn image(&mut self, media: &MediaId) -> Element {
        let mut e = Element::new("draw:image");
        let Some(path) = self.paths.get(media) else { return e };
        if self.kind == Kind::Flat {
            if let Some(m) = self.doc.media.get(media) {
                let mut data = Element::new("office:binary-data");
                data.text_node(&base64::engine::general_purpose::STANDARD.encode(&m.bytes));
                e.push(data);
                e.set("rt:media", media.0.clone());
                self.inlined.insert(media.clone());
            }
            return e;
        }
        e.with("xlink:href", path.clone()).with("xlink:type", "simple").with("xlink:show", "embed").with("xlink:actuate", "onLoad")
    }
}
