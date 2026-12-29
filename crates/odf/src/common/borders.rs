//! Borders and backgrounds, shared by paragraphs, cells, pages and frames.

use crate::common::units::{color, length, parse_length};
use crate::common::xml::Element;
use rt_core::{Color, Length};
use rt_document::{Border, BorderStyle, Shading};

pub const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];

const STYLES: &[(BorderStyle, &str)] = &[
    (BorderStyle::Single, "solid"),
    (BorderStyle::Double, "double"),
    (BorderStyle::Dotted, "dotted"),
    (BorderStyle::Dashed, "dashed"),
    (BorderStyle::DotDash, "dash-dot"),
    (BorderStyle::DotDotDash, "dash-dot-dot"),
    (BorderStyle::Inset, "inset"),
    (BorderStyle::Outset, "outset"),
    (BorderStyle::Groove, "groove"),
    (BorderStyle::Ridge, "ridge"),
];
const ALL_STYLES: [BorderStyle; 14] = {
    use BorderStyle::*;
    [None, Single, Double, Thick, Dotted, Dashed, DotDash, DotDotDash, Triple, Wave, Inset, Outset, Groove, Ridge]
};

/// True when the element says anything about its borders.
pub fn has_borders(e: &Element) -> bool {
    e.attrs.iter().any(|(k, _)| k.starts_with("fo:border") || k.starts_with("rt:border"))
}

/// Border of one side: top, right, bottom, left.
pub fn read(e: &Element, side: &str) -> Option<Border> {
    if let Some(exact) = e.attr(&format!("rt:border-{side}")) {
        return decode(exact);
    }
    let text = e.attr(&format!("fo:border-{side}")).or_else(|| e.attr("fo:border"))?;
    let padding = e.attr(&format!("fo:padding-{side}")).or_else(|| e.attr("fo:padding")).and_then(parse_length);
    let mut border = Border { style: BorderStyle::Single, width: Length::ZERO, color: None, padding: padding.unwrap_or_default() };
    for word in text.split_whitespace() {
        if let Some(width) = parse_length(word) {
            border.width = width
        } else if let Some(c) = Color::from_hex(word) {
            border.color = Some(c)
        } else if word == "none" || word == "hidden" {
            return Option::None;
        } else if let Some((s, _)) = STYLES.iter().find(|(_, n)| *n == word) {
            border.style = *s
        } else if word == "fine-dashed" {
            border.style = BorderStyle::Dashed
        } else if word == "double-thin" {
            border.style = BorderStyle::Double
        }
    }
    Some(border)
}

/// The padding of a side that has no line, held as a border of no style.
pub fn padding_alone(e: &Element, side: &str) -> Option<Border> {
    let padding = e.attr(&format!("fo:padding-{side}")).or_else(|| e.attr("fo:padding")).and_then(parse_length)?;
    (padding > Length::ZERO).then_some(Border { style: BorderStyle::None, width: Length::ZERO, color: None, padding })
}

fn decode(text: &str) -> Option<Border> {
    let mut words = text.split(' ');
    let name = words.next()?;
    let style = ALL_STYLES.into_iter().find(|s| format!("{s:?}") == name)?;
    let emu = |w: Option<&str>| w.and_then(|w| w.parse().ok()).map(Length);
    let width = emu(words.next())?;
    let color = words.next().and_then(Color::from_hex);
    Some(Border { style, width, color, padding: emu(words.next())? })
}

/// Writes one side; `None` is written as "no line".
pub fn write(e: &mut Element, side: &str, border: Option<Border>) {
    let Some(b) = border else { return e.set(&format!("fo:border-{side}"), "none") };
    if b.style == BorderStyle::None && b.width == Length::ZERO && b.color.is_none() {
        e.set(&format!("fo:border-{side}"), "none");
        return e.set(&format!("fo:padding-{side}"), length(b.padding));
    }
    let name = STYLES.iter().find(|(s, _)| *s == b.style).map(|(_, n)| *n);
    let fallback = match b.style {
        BorderStyle::None => "none",
        BorderStyle::Triple => "double",
        _ => "solid",
    };
    let value = format!("{} {} {}", length(b.width), name.unwrap_or(fallback), color(b.color.unwrap_or(Color::BLACK)));
    e.set(&format!("fo:border-{side}"), value);
    e.set(&format!("fo:padding-{side}"), length(b.padding));
    if b.style == BorderStyle::Double {
        let third = length(b.width / 3);
        e.set(&format!("style:border-line-width-{side}"), format!("{third} {third} {third}"));
    }
    if name.is_none() || b.color.is_none() {
        exact(e, side, b)
    }
}

/// Records a border as the model holds it, for what OpenDocument cannot say.
pub fn exact(e: &mut Element, side: &str, b: Border) {
    let c = b.color.map_or("-".into(), Color::to_hex);
    e.set(&format!("rt:border-{side}"), format!("{:?} {} {c} {}", b.style, b.width.0, b.padding.0));
}

/// `fo:background-color`, with the pattern Word can add.
pub fn read_shading(e: &Element) -> Option<Shading> {
    if let Some(exact) = e.attr("rt:shading") {
        let mut words = exact.split(' ');
        let mut next = || words.next().and_then(Color::from_hex);
        let (fill, foreground) = (next(), next());
        let pattern = words.next().and_then(|w| w.parse().ok()).unwrap_or(0);
        return Some(Shading { fill, foreground, pattern });
    }
    let value = e.attr("fo:background-color")?;
    Some(Shading { fill: Color::from_hex(value), ..Shading::default() })
}

pub fn write_shading(e: &mut Element, s: Shading) {
    e.set("fo:background-color", s.fill.map_or("transparent".into(), color));
    if s.foreground.is_some() || s.pattern != 0 {
        let hex = |c: Option<Color>| c.map_or("-".into(), Color::to_hex);
        e.set("rt:shading", format!("{} {} {}", hex(s.fill), hex(s.foreground), s.pattern));
    }
}
