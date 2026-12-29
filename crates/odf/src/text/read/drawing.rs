//! Frames, pictures and shapes.

use super::Reader;
use super::paragraph::{Builder, Format};
use crate::common::borders;
use crate::common::units::{parse_length, parse_percent};
use crate::common::xml::{Element, Node};
use crate::text::image;
use base64::Engine;
use rt_core::{Color, Error, Insets, Length, NodeId, Point, Result, Size};
use rt_document::{
    Anchor, Border, BorderStyle, Crop, Drawing, DrawingKind, HorizontalAlign, HorizontalFrom, Inline, Media, MediaId, Shape, ShapeKind,
    VerticalAlign, VerticalFrom, Wrap,
};
use std::collections::BTreeMap;
use std::sync::Arc;

pub(super) fn add_media(media: &mut BTreeMap<MediaId, Arc<Media>>, path: &str, bytes: &[u8]) {
    media.entry(MediaId(path.into())).or_insert_with(|| Arc::new(Media { mime: image::mime(path, bytes).into(), bytes: bytes.to_vec() }));
}

fn len(e: &Element, name: &str) -> Option<Length> {
    e.attr(name).and_then(parse_length)
}

/// Turns `rotate(a) translate(x y)` and the unrotated size into the clockwise angle and the corner before turning.
fn placement(e: &Element, size: Size) -> (f64, Point) {
    let mut corner = Point::new(len(e, "svg:x").unwrap_or_default(), len(e, "svg:y").unwrap_or_default());
    let (mut angle, mut x, mut y) = (0.0_f64, 0.0, 0.0);
    let Some(transform) = e.attr("draw:transform") else { return (0.0, corner) };
    for step in transform.split(')') {
        let Some((name, args)) = step.split_once('(') else { continue };
        let mut words = args.split_whitespace();
        match name.trim() {
            "rotate" => angle = words.next().and_then(|a| a.parse::<f64>().ok()).filter(|a| a.is_finite()).unwrap_or(0.0),
            "translate" => {
                x = words.next().and_then(parse_length).unwrap_or_default().0 as f64;
                y = words.next().and_then(parse_length).unwrap_or_default().0 as f64;
            }
            _ => {}
        }
    }
    // The file turns counterclockwise around the origin, then moves; the model turns around the centre.
    let (sin, cos) = angle.sin_cos();
    let (w, h) = (size.width.0 as f64 / 2.0, size.height.0 as f64 / 2.0);
    corner = Point::new(Length((x + w * cos + h * sin - w).round() as i64), Length((y - w * sin + h * cos - h).round() as i64));
    let degrees = (-angle.to_degrees() * 100.0).round() / 100.0;
    (degrees.rem_euclid(360.0), corner)
}

fn wrap(g: &Element) -> (Wrap, bool) {
    let behind = g.attr("style:run-through") == Some("background");
    let wrap = match g.attr("style:wrap") {
        Some("run-through") => Wrap::None,
        Some("none") | None => Wrap::TopAndBottom,
        _ if g.attr("style:wrap-contour") == Some("true") => Wrap::Tight,
        _ => Wrap::Square,
    };
    (wrap, behind)
}

fn anchor(e: &Element, g: &Element, kind: &str, corner: Point) -> Anchor {
    let page = kind == "page";
    let horizontal_from = match g.attr("style:horizontal-rel") {
        Some("page") => HorizontalFrom::Page,
        Some("page-content") => HorizontalFrom::Margin,
        Some("char") => HorizontalFrom::Character,
        Some(_) => HorizontalFrom::Column,
        None if page => HorizontalFrom::Page,
        None => HorizontalFrom::Column,
    };
    let horizontal = match g.attr("style:horizontal-pos") {
        Some("left") => HorizontalAlign::Left,
        Some("center") => HorizontalAlign::Center,
        Some("right") => HorizontalAlign::Right,
        Some("inside") => HorizontalAlign::Inside,
        Some("outside") => HorizontalAlign::Outside,
        _ => HorizontalAlign::Offset(corner.x),
    };
    let vertical_from = match g.attr("style:vertical-rel") {
        Some("page") => VerticalFrom::Page,
        Some("page-content") => VerticalFrom::Margin,
        Some("line" | "char" | "baseline" | "text") => VerticalFrom::Line,
        Some(_) => VerticalFrom::Paragraph,
        None if page => VerticalFrom::Page,
        None => VerticalFrom::Paragraph,
    };
    let vertical = match g.attr("style:vertical-pos") {
        Some("top") => VerticalAlign::Top,
        Some("middle") => VerticalAlign::Center,
        Some("bottom") => VerticalAlign::Bottom,
        _ => VerticalAlign::Offset(corner.y),
    };
    let margin = |side: &str| len(g, &format!("fo:margin-{side}")).or_else(|| len(g, "fo:margin")).unwrap_or_default();
    let (wrap, behind_text) = wrap(g);
    Anchor::Floating {
        horizontal: (horizontal_from, horizontal),
        vertical: (vertical_from, vertical),
        wrap,
        distance: Insets { top: margin("top"), right: margin("right"), bottom: margin("bottom"), left: margin("left") },
        behind_text,
        z: e.attr("draw:z-index").and_then(|z| z.parse().ok()).unwrap_or(0),
    }
}

/// `rect(top, right, bottom, left)`, lengths of the picture at its natural size.
fn crop(g: &Element, picture: &[u8]) -> Crop {
    let values = g.attr("fo:clip").and_then(|c| c.strip_prefix("rect(")?.strip_suffix(')'));
    let (Some(values), Some(natural)) = (values, image::natural_size(picture)) else { return Crop::default() };
    let mut parts = values.split([',', ' ']).filter(|w| !w.is_empty()).map(|w| parse_length(w).unwrap_or_default().0 as f64);
    let mut share = |total: Length| {
        let v = parts.next().unwrap_or(0.0) / total.0.max(1) as f64;
        ((v * 10_000.0).round() / 10_000.0).clamp(-10.0, 1.0)
    };
    Crop { top: share(natural.height), right: share(natural.width), bottom: share(natural.height), left: share(natural.width) }
}

fn frame_border(g: &Element) -> Option<Border> {
    borders::read(g, "top")
}

fn shape_border(g: &Element) -> Option<Border> {
    if g.attr("rt:border-top").is_some() {
        return borders::read(g, "top");
    }
    let style = match g.attr("draw:stroke")? {
        "solid" => BorderStyle::Single,
        "dash" => BorderStyle::Dashed,
        _ => return None,
    };
    let color = g.attr("svg:stroke-color").and_then(Color::from_hex);
    Some(Border { style, width: len(g, "svg:stroke-width").unwrap_or_default(), color, padding: Length::ZERO })
}

fn fill(g: &Element) -> Option<Color> {
    match g.attr("draw:fill") {
        Some("none") => None,
        Some(_) => g.attr("draw:fill-color").and_then(Color::from_hex),
        None => g.attr("fo:background-color").and_then(Color::from_hex),
    }
}

fn metafile(image: &Element) -> bool {
    image.attr("xlink:href").is_some_and(|href| [".wmf", ".emf"].iter().any(|end| href.to_ascii_lowercase().ends_with(end)))
}

impl Reader<'_> {
    /// The colour filling a shape or frame; a gradient gives its mean colour.
    fn fill_of(&self, g: &Element) -> Option<Color> {
        let gradient = g.attr("draw:fill-gradient-name").filter(|_| g.attr("draw:fill") == Some("gradient"));
        gradient.and_then(|name| self.pages.gradients.get(name)).copied().or_else(|| fill(g))
    }

    /// Graphic properties of a frame: its own on top of those of the parent styles.
    fn graphic(&self, name: Option<&str>) -> Element {
        let mut out = Element::default();
        let mut next = name.and_then(|n| self.auto.get(&("graphic".into(), n.into())).or_else(|| self.pages.graphics.get(n)));
        for _ in 0..16 {
            let Some(style) = next else { break };
            if let Some(p) = style.child("style:graphic-properties") {
                for (k, v) in &p.attrs {
                    if out.attr(k).is_none() {
                        out.set(k, v.clone())
                    }
                }
            }
            next = style.attr("style:parent-style-name").and_then(|n| self.pages.graphics.get(n));
        }
        out
    }

    pub(super) fn drawing_into(&mut self, e: &Element, format: &Format, out: &mut Builder) -> Result<()> {
        match self.drawing(e, 0)? {
            Some(drawing) => {
                out.object(Inline::Drawing(Box::new(drawing)), format);
                if let Some(object) = e.child("draw:object").or_else(|| e.child("draw:object-ole")) {
                    let xml = format!("<rt:unknown>{}</rt:unknown>", self.portable(object.clone()));
                    out.object(Inline::Unknown { format: "odf-object".into(), xml, fallback: String::new() }, format)
                }
            }
            None => {
                let unknown = self.unknown(e);
                out.object(unknown, format)
            }
        }
        Ok(())
    }

    /// `None` when the model cannot hold the object.
    fn drawing(&mut self, e: &Element, depth: usize) -> Result<Option<Drawing>> {
        if depth > 16 {
            return Err(Error::TooLarge("groups nested too deeply".into()));
        }
        let g = self.graphic(e.attr("draw:style-name"));
        let width = len(e, "svg:width").or_else(|| len(e, "fo:min-width"));
        let box_height = e.child("draw:text-box").and_then(|b| len(b, "fo:min-height"));
        let height = len(e, "svg:height").or_else(|| len(e, "fo:min-height")).or(box_height);
        let mut size = Size::new(width.unwrap_or_default(), height.unwrap_or_default());
        let mut flips = (g.attr("style:mirror").is_some_and(|m| m.starts_with("horizontal")), false);
        let mut origin = None;
        let mut border = shape_border(&g);
        let kind = match e.name.as_str() {
            "draw:frame" => {
                border = frame_border(&g);
                self.frame(e, &g)?
            }
            "draw:g" => self.group(e, depth, &mut size, &mut origin)?,
            "draw:line" => {
                let point = |n: &str| len(e, n).unwrap_or_default();
                let (x1, y1, x2, y2) = (point("svg:x1"), point("svg:y1"), point("svg:x2"), point("svg:y2"));
                size = Size::new((x2 - x1).abs(), (y2 - y1).abs());
                flips = (x2 < x1, y2 < y1);
                origin = Some(Point::new(x1.min(x2), y1.min(y2)));
                let kind = if g.attr("draw:marker-end").is_some_and(|m| !m.is_empty()) { ShapeKind::Arrow } else { ShapeKind::Line };
                Some(self.shape(e, &g, kind)?)
            }
            "draw:rect" => {
                let radius = len(e, "draw:corner-radius").filter(|r| r.0 > 0);
                let exact = e.attr("rt:radius").and_then(|r| r.parse().ok());
                let share = radius.map(|r| r.0 as f64 / size.width.min(size.height).0.max(1) as f64);
                let kind = match exact.or(share) {
                    Some(radius) => ShapeKind::RoundedRectangle { radius },
                    None => ShapeKind::Rectangle,
                };
                Some(self.shape(e, &g, kind)?)
            }
            "draw:ellipse" | "draw:circle" if e.attr("draw:kind").is_none_or(|k| k == "full") => {
                Some(self.shape(e, &g, ShapeKind::Ellipse)?)
            }
            "draw:path" => match e.attr("rt:path") {
                Some(path) => Some(self.shape(e, &g, ShapeKind::Path(path.into()))?),
                None => None,
            },
            "draw:custom-shape" => {
                let geometry = e.child("draw:enhanced-geometry");
                flips.0 |= geometry.and_then(|g| g.attr("draw:mirror-horizontal")) == Some("true");
                flips.1 |= geometry.and_then(|g| g.attr("draw:mirror-vertical")) == Some("true");
                let kind = match geometry.and_then(|g| g.attr("draw:type")) {
                    Some("rectangle") => Some(ShapeKind::Rectangle),
                    Some("round-rectangle") => Some(ShapeKind::RoundedRectangle { radius: 0.1667 }),
                    Some("ellipse") => Some(ShapeKind::Ellipse),
                    Some("isosceles-triangle") => Some(ShapeKind::Triangle),
                    _ => None,
                };
                match kind {
                    Some(kind) => Some(self.shape(e, &g, kind)?),
                    None => None,
                }
            }
            _ => None,
        };
        let Some(kind) = kind else { return Ok(None) };
        if e.name == "draw:frame" {
            flips.1 = g.attr("rt:flip-vertical") == Some("true");
        }
        let (rotation, mut corner) = placement(e, size);
        if let Some(origin) = origin {
            corner = origin
        }
        let anchored = e.attr("text:anchor-type").or_else(|| g.attr("text:anchor-type")).unwrap_or("paragraph");
        let anchor = if anchored == "as-char" || depth > 0 { Anchor::Inline } else { anchor(e, &g, anchored, corner) };
        let text = |name: &str| e.child(name).map(Element::text);
        let id = NodeId::new();
        // The model places a picture of the line on the baseline: a shift of its own is kept beside it.
        let shift = len(e, "svg:y").filter(|y| y.0 != 0 && matches!(anchor, Anchor::Inline) && depth == 0);
        if let Some(shift) = shift.filter(|_| g.attr("style:vertical-pos") == Some("from-top")) {
            let from = g.attr("style:vertical-rel").unwrap_or_default();
            self.doc.meta.custom.insert(format!("rt:inline-shift:{}", id.0), format!("{} {from}", shift.0));
        }
        Ok(Some(Drawing {
            id,
            kind,
            size,
            anchor,
            rotation,
            flip_horizontal: flips.0,
            flip_vertical: flips.1,
            border,
            name: e.attr("draw:name").unwrap_or_default().into(),
            description: text("svg:desc").or_else(|| text("svg:title")).unwrap_or_default(),
        }))
    }

    fn shape(&mut self, e: &Element, g: &Element, kind: ShapeKind) -> Result<DrawingKind> {
        let text: Vec<&Element> = e.elements().filter(|c| matches!(c.name.as_str(), "text:p" | "text:list")).collect();
        let blocks = if text.is_empty() { Vec::new() } else { self.story(text.into_iter())? };
        Ok(DrawingKind::Shape(Shape { kind, fill: self.fill_of(g), blocks }))
    }

    fn frame(&mut self, e: &Element, g: &Element) -> Result<Option<DrawingKind>> {
        // An embedded object comes with a picture of itself, which can be shown.
        let embedded = |c: &&Element| matches!(c.name.as_str(), "draw:object" | "draw:object-ole");
        let replaced = e.elements().any(|c| c.name == "draw:image") && e.elements().any(|c| embedded(&c));
        // A metafile comes with a raster copy of itself, which every reader can draw.
        let raster = e.elements().any(|c| c.name == "draw:image" && !metafile(c));
        for child in e.elements().filter(|c| !(replaced && embedded(c) || raster && c.name == "draw:image" && metafile(c))) {
            match child.name.as_str() {
                "draw:image" => {
                    let Some(media) = self.picture_of(child)? else { return Ok(None) };
                    let bytes = self.doc.media.get(&media).map_or(&[][..], |m| &m.bytes);
                    let crop = crop(g, bytes);
                    let opacity = g.attr("draw:image-opacity").or_else(|| g.attr("loext:opacity")).and_then(parse_percent);
                    return Ok(Some(DrawingKind::Image { media, crop, opacity: opacity.unwrap_or(1.0).clamp(0.0, 1.0) }));
                }
                "draw:text-box" => {
                    let side = |s: &str| len(g, &format!("fo:padding-{s}")).or_else(|| len(g, "fo:padding")).unwrap_or_default();
                    let padding = Insets { top: side("top"), right: side("right"), bottom: side("bottom"), left: side("left") };
                    let outer = self.room;
                    let width = len(e, "svg:width").or_else(|| len(e, "fo:min-width")).unwrap_or_default();
                    if width > padding.left + padding.right {
                        self.room = width - padding.left - padding.right;
                    }
                    let blocks = self.story(child.elements());
                    self.room = outer;
                    let blocks = blocks?;
                    return Ok(Some(DrawingKind::TextFrame { blocks, padding, fill: self.fill_of(g) }));
                }
                "draw:object" | "draw:object-ole" | "draw:plugin" | "draw:applet" | "draw:floating-frame" => return Ok(None),
                _ => {}
            }
        }
        Ok(None)
    }

    /// The media of a `draw:image`, taken from the package or from the data inside the element.
    fn picture_of(&mut self, image: &Element) -> Result<Option<MediaId>> {
        if let Some(data) = image.child("office:binary-data") {
            let text: String = data.children.iter().filter_map(|n| if let Node::Text(t) = n { Some(t.as_str()) } else { None }).collect();
            let text: String = text.chars().filter(|c| !c.is_ascii_whitespace()).collect();
            let bytes = base64::engine::general_purpose::STANDARD.decode(text).map_err(|e| Error::invalid("office:binary-data", e))?;
            let mime = image::mime("", &bytes);
            let own = image.attr("rt:media").map(|id| MediaId(id.into()));
            let same = own.or_else(|| self.doc.media.iter().find(|(_, m)| m.bytes == bytes).map(|(id, _)| id.clone()));
            let id = same.unwrap_or_else(|| {
                let mut n = self.doc.media.len() + 1;
                loop {
                    let id = MediaId(format!("Pictures/m{n}.{}", image::extension(mime)));
                    if !self.doc.media.contains_key(&id) && self.files.get(&id.0).is_none() {
                        break id;
                    }
                    n += 1;
                }
            });
            add_media(&mut self.doc.media, &id.0, &bytes);
            return Ok(Some(id));
        }
        let Some(href) = image.attr("xlink:href") else { return Ok(None) };
        let path = href.trim_start_matches("./");
        Ok(self.files.get(path).map(|bytes| {
            add_media(&mut self.doc.media, path, bytes);
            MediaId(path.into())
        }))
    }

    fn group(&mut self, e: &Element, depth: usize, size: &mut Size, origin: &mut Option<Point>) -> Result<Option<DrawingKind>> {
        let mut children = Vec::new();
        for child in e.elements().filter(|c| c.name.starts_with("draw:")) {
            let Some(drawing) = self.drawing(child, depth + 1)? else { return Ok(None) };
            let at = if child.name == "draw:line" {
                let point = |a: &str, b: &str| len(child, a).unwrap_or_default().min(len(child, b).unwrap_or_default());
                Point::new(point("svg:x1", "svg:x2"), point("svg:y1", "svg:y2"))
            } else {
                placement(child, drawing.size).1
            };
            children.push((at, drawing));
        }
        let left = children.iter().map(|(p, _)| p.x).min().unwrap_or_default();
        let top = children.iter().map(|(p, _)| p.y).min().unwrap_or_default();
        let right = children.iter().map(|(p, d)| p.x + d.size.width).max().unwrap_or_default();
        let bottom = children.iter().map(|(p, d)| p.y + d.size.height).max().unwrap_or_default();
        *size = Size::new(right - left, bottom - top);
        *origin = Some(Point::new(left, top));
        for (at, _) in &mut children {
            *at = Point::new(at.x - left, at.y - top)
        }
        Ok(Some(DrawingKind::Group(children)))
    }
}
