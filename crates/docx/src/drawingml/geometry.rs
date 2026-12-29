use super::{Theme, fill_color};
use crate::values::{emu, hex_out, number};
use crate::xml::Element;
use rt_core::{Color, Length};
use rt_document::{Border, BorderStyle, ShapeKind};

const UNIT: f64 = 100_000.0;

/// Shape of a `spPr`: preset or custom geometry.
pub fn shape_kind(properties: &Element) -> ShapeKind {
    if let Some(custom) = properties.child("a:custGeom") {
        return ShapeKind::Path(svg_path(custom));
    }
    let preset = properties.child("a:prstGeom");
    match preset.and_then(|p| p.attr("prst")).unwrap_or("rect") {
        "roundRect" => {
            let guide = preset.and_then(|p| p.path(&["a:avLst", "a:gd"])).and_then(|g| g.attr("fmla"));
            let radius = guide.and_then(|f| f.strip_prefix("val ")).and_then(number).map_or(0.16667, |v| v / UNIT);
            ShapeKind::RoundedRectangle { radius }
        }
        "ellipse" => ShapeKind::Ellipse,
        "line" | "straightConnector1" => {
            let arrow = properties.child("a:ln").is_some_and(|l| {
                ["a:headEnd", "a:tailEnd"].iter().any(|n| l.child(n).and_then(|e| e.attr("type")).is_some_and(|t| t != "none"))
            });
            if arrow { ShapeKind::Arrow } else { ShapeKind::Line }
        }
        "triangle" => ShapeKind::Triangle,
        _ => ShapeKind::Rectangle,
    }
}

/// Preset name of a shape; paths use [`custom_geometry`].
pub fn preset_of(kind: &ShapeKind) -> &'static str {
    match kind {
        ShapeKind::RoundedRectangle { .. } => "roundRect",
        ShapeKind::Ellipse => "ellipse",
        ShapeKind::Line | ShapeKind::Arrow => "line",
        ShapeKind::Triangle => "triangle",
        ShapeKind::Rectangle | ShapeKind::Path(_) => "rect",
    }
}

/// The first path of a custom geometry as an SVG path in a unit square.
fn svg_path(custom: &Element) -> String {
    let Some(path) = custom.path(&["a:pathLst", "a:path"]) else { return String::new() };
    let size = |key| path.attr(key).and_then(number).filter(|v| *v > 0.0).unwrap_or(UNIT);
    let (w, h) = (size("w"), size("h"));
    let mut out = Vec::new();
    for step in path.elements() {
        let letter = match step.name.as_str() {
            "a:moveTo" => "M",
            "a:lnTo" => "L",
            "a:cubicBezTo" => "C",
            "a:close" => "Z",
            _ => continue,
        };
        out.push(letter.to_owned());
        for point in step.elements() {
            let at = |key, size| point.attr(key).and_then(number).unwrap_or(0.0) / size;
            out.push(format!("{} {}", at("x", w), at("y", h)));
        }
    }
    out.join(" ")
}

/// `a:custGeom` of an SVG path made of `M`, `L`, `C` and `Z`.
pub fn custom_geometry(svg: &str) -> Element {
    let mut path = Element::new("a:path").with("w", UNIT).with("h", UNIT);
    let mut tokens = svg.split([' ', ',']).filter(|t| !t.is_empty()).peekable();
    while let Some(token) = tokens.next() {
        let (name, points) = match token {
            "M" => ("a:moveTo", 1),
            "L" => ("a:lnTo", 1),
            "C" => ("a:cubicBezTo", 3),
            "Z" => ("a:close", 0),
            _ => continue,
        };
        let mut step = Element::new(name);
        let mut next = || tokens.next_if(|t| number(t).is_some()).and_then(number).map(|v| (v * UNIT).round() as i64);
        for _ in 0..points {
            if let (Some(x), Some(y)) = (next(), next()) {
                step.push(Element::new("a:pt").with("x", x).with("y", y));
            }
        }
        path.push(step);
    }
    Element::new("a:custGeom").child_el(Element::new("a:avLst")).child_el(Element::new("a:pathLst").child_el(path))
}

/// Outline of an `a:ln` element.
pub(crate) fn line_of(ln: &Element, theme: &Theme) -> Option<Border> {
    if ln.child("a:noFill").is_some() {
        return None;
    }
    let style = match ln.child("a:prstDash").and_then(|d| d.attr("val")) {
        Some("dot" | "sysDot") => BorderStyle::Dotted,
        Some("dash" | "sysDash" | "lgDash") => BorderStyle::Dashed,
        Some("dashDot" | "sysDashDot" | "lgDashDot") => BorderStyle::DotDash,
        Some(v) if v.ends_with("DotDot") => BorderStyle::DotDotDash,
        _ => BorderStyle::Single,
    };
    let width = ln.attr("w").and_then(emu).unwrap_or(Length(9525));
    Some(Border { style, width, color: fill_color(ln, theme), padding: Length::ZERO })
}

fn solid(color: Color) -> Element {
    let mut rgb = Element::new("a:srgbClr").with("val", hex_out(color));
    if color.a < 255 {
        rgb.push(Element::new("a:alpha").with("val", (f64::from(color.a) / 255.0 * UNIT).round()));
    }
    Element::new("a:solidFill").child_el(rgb)
}

/// The geometry, fill and outline children of a `spPr`, in schema order.
pub fn shape_properties(kind: &ShapeKind, fill: Option<Color>, border: Option<&Border>) -> Vec<Element> {
    let geometry = match kind {
        ShapeKind::Path(svg) => custom_geometry(svg),
        _ => {
            let mut list = Element::new("a:avLst");
            if let ShapeKind::RoundedRectangle { radius } = kind {
                list.push(Element::new("a:gd").with("name", "adj").with("fmla", format!("val {}", (radius * UNIT).round())));
            }
            Element::new("a:prstGeom").with("prst", preset_of(kind)).child_el(list)
        }
    };
    let mut ln = Element::new("a:ln");
    match border.filter(|b| b.style != BorderStyle::None) {
        Some(border) => {
            ln = ln.with("w", border.width.0.max(0));
            ln.push(solid(border.color.unwrap_or(Color::BLACK)));
            let dash = match border.style {
                BorderStyle::Dotted => "dot",
                BorderStyle::Dashed => "dash",
                BorderStyle::DotDash => "dashDot",
                BorderStyle::DotDotDash => "lgDashDotDot",
                _ => "solid",
            };
            ln.push(Element::new("a:prstDash").with("val", dash));
        }
        None => ln.push(Element::new("a:noFill")),
    }
    if *kind == ShapeKind::Arrow {
        ln.push(Element::new("a:tailEnd").with("type", "triangle"));
    }
    vec![geometry, fill.map_or_else(|| Element::new("a:noFill"), solid), ln]
}
