use super::Theme;
use crate::values::{hex, number};
use crate::xml::Element;
use rt_core::Color;

fn hsl(c: Color) -> (f64, f64, f64) {
    let [r, g, b] = [c.r, c.g, c.b].map(|v| f64::from(v) / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((max + min) / 2.0, max - min);
    if d == 0.0 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h, s, l)
}

fn from_hsl(h: f64, s: f64, l: f64) -> Color {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - (h.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let byte = |v: f64| ((v + l - c / 2.0) * 255.0).round().clamp(0.0, 255.0) as u8;
    Color::rgb(byte(r), byte(g), byte(b))
}

fn luminance(color: Color, change: impl Fn(f64) -> f64) -> Color {
    let (h, s, l) = hsl(color);
    from_hsl(h, s, change(l).clamp(0.0, 1.0))
}

/// The `themeTint` and `themeShade` of WordprocessingML, hexadecimal bytes applied to the luminance.
pub(crate) fn tint_shade(mut color: Color, tint: Option<&str>, shade: Option<&str>) -> Color {
    let byte = |v: Option<&str>| v.and_then(|v| u8::from_str_radix(v, 16).ok()).map(|v| f64::from(v) / 255.0);
    if let Some(t) = byte(tint) {
        color = luminance(color, |l| l * t + 1.0 - t);
    }
    if let Some(s) = byte(shade) {
        color = luminance(color, |l| l * s);
    }
    color
}

/// Reads one colour element (`a:srgbClr`, `a:schemeClr`, …) with its modifiers.
pub fn parse_color(element: &Element, theme: &Theme) -> Option<Color> {
    let value = element.attr("val");
    let mut color = match element.name.as_str() {
        "a:srgbClr" => hex(value?)?,
        "a:schemeClr" => theme.color(value?)?,
        "a:sysClr" => hex(element.attr("lastClr")?)?,
        "a:prstClr" => match value? {
            "black" => Color::BLACK,
            "white" => Color::WHITE,
            "red" => Color::rgb(255, 0, 0),
            "green" => Color::rgb(0, 128, 0),
            "blue" => Color::rgb(0, 0, 255),
            "yellow" => Color::rgb(255, 255, 0),
            _ => return None,
        },
        _ => return None,
    };
    for modifier in element.elements() {
        let Some(v) = modifier.attr("val").and_then(number).map(|v| v / 100_000.0) else { continue };
        match modifier.name.as_str() {
            "a:lumMod" => color = luminance(color, |l| l * v),
            "a:lumOff" => color = luminance(color, |l| l + v),
            "a:tint" => color = luminance(color, |l| l * v + 1.0 - v),
            "a:shade" => color = luminance(color, |l| l * v),
            "a:alpha" => color.a = (v * 255.0).round().clamp(0.0, 255.0) as u8,
            _ => {}
        }
    }
    Some(color)
}

/// Colour of the `a:solidFill` child of shape or line properties; a gradient gives its first stop.
pub fn fill_color(properties: &Element, theme: &Theme) -> Option<Color> {
    let holder = properties.child("a:solidFill").or_else(|| properties.path(&["a:gradFill", "a:gsLst", "a:gs"]))?;
    holder.elements().find_map(|e| parse_color(e, theme))
}
