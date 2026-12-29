//! Formats written as CSS declarations.

use rt_core::{Color, Length};
use rt_document::{Alignment, Border, BorderStyle, CharFormat, LineSpacing, ParaFormat, UnderlineStyle, VerticalPosition};

pub(super) fn points(length: Length) -> String {
    let value = (length.to_pt() * 100.0).round() / 100.0;
    format!("{value}pt")
}

pub(super) fn hex(color: Color) -> String {
    format!("#{}", color.to_hex())
}

fn family(name: &str) -> String {
    let safe: String = name.chars().filter(|c| !matches!(c, '\'' | '"' | ';' | '<' | '>' | '{' | '}' | '\\') && !c.is_control()).collect();
    format!("'{safe}'")
}

pub(super) fn border(line: Option<Border>) -> Option<String> {
    let line = line.filter(|l| l.style != BorderStyle::None)?;
    let style = match line.style {
        BorderStyle::Double | BorderStyle::Triple => "double",
        BorderStyle::Dotted => "dotted",
        BorderStyle::Dashed | BorderStyle::DotDash | BorderStyle::DotDotDash => "dashed",
        BorderStyle::Inset => "inset",
        BorderStyle::Outset => "outset",
        BorderStyle::Groove => "groove",
        BorderStyle::Ridge => "ridge",
        _ => "solid",
    };
    Some(format!("{} {style} {}", points(line.width), hex(line.color.unwrap_or(Color::BLACK))))
}

/// Declarations that turn `base` into `format`, leaving out what tags express.
pub(super) fn chars(format: &CharFormat, base: &CharFormat) -> Vec<String> {
    let mut out = Vec::new();
    let mut add = |changed: bool, text: String| {
        if changed {
            out.push(text)
        }
    };
    add(format.font != base.font, format!("font-family:{}", family(&format.font)));
    add(format.size != base.size, format!("font-size:{}", points(format.size)));
    add(base.bold && !format.bold, "font-weight:normal".into());
    add(base.italic && !format.italic, "font-style:normal".into());
    add(format.color != base.color, format!("color:{}", hex(format.color.unwrap_or(Color::BLACK))));
    add(
        format.highlight != base.highlight,
        format.highlight.map_or("background:transparent".into(), |c| format!("background-color:{}", hex(c))),
    );
    add(format.small_caps != base.small_caps, format!("font-variant:{}", if format.small_caps { "small-caps" } else { "normal" }));
    add(format.all_caps != base.all_caps, format!("text-transform:{}", if format.all_caps { "uppercase" } else { "none" }));
    add(format.spacing != base.spacing, format!("letter-spacing:{}", points(format.spacing)));
    let lines = (format.underline.style, format.strike || format.double_strike);
    let base_lines = (base.underline.style, base.strike || base.double_strike);
    add(base_lines.0 != UnderlineStyle::None && lines.0 == UnderlineStyle::None || base_lines.1 && !lines.1, "text-decoration:none".into());
    add(format.position != base.position && format.position == VerticalPosition::Baseline, "vertical-align:baseline".into());
    out
}

/// The `<u>` element with the line style it needs.
pub(super) fn underline_tag(style: UnderlineStyle) -> String {
    let css = match style {
        UnderlineStyle::Double => "double",
        UnderlineStyle::Dotted => "dotted",
        UnderlineStyle::Dashed | UnderlineStyle::LongDash | UnderlineStyle::DotDash | UnderlineStyle::DotDotDash => "dashed",
        UnderlineStyle::Wave => "wavy",
        _ => return "u".into(),
    };
    format!("u style=\"text-decoration-style:{css}\"")
}

fn alignment(value: Alignment) -> &'static str {
    match value {
        Alignment::Start => "left",
        Alignment::Center => "center",
        Alignment::End => "right",
        Alignment::Justify | Alignment::Distribute => "justify",
    }
}

/// Declarations that turn the paragraph format `base` into `format`; all of the box when there is no base.
pub(super) fn paragraph(format: &ParaFormat, base: Option<&ParaFormat>) -> Vec<String> {
    let mut out = Vec::new();
    let mut add = |name: &str, value: String, changed: bool| {
        if changed || base.is_none() {
            out.push(format!("{name}:{value}"))
        }
    };
    let differs = |test: fn(&ParaFormat, &ParaFormat) -> bool| base.is_some_and(|b| test(format, b));
    add("margin-top", points(format.space_before), differs(|a, b| a.space_before != b.space_before));
    add("margin-bottom", points(format.space_after), differs(|a, b| a.space_after != b.space_after));
    add("margin-left", points(format.indent_start), differs(|a, b| a.indent_start != b.indent_start));
    add("margin-right", points(format.indent_end), differs(|a, b| a.indent_end != b.indent_end));
    add("text-indent", points(format.indent_first), differs(|a, b| a.indent_first != b.indent_first));
    add("text-align", alignment(format.alignment).into(), differs(|a, b| a.alignment != b.alignment));
    let spacing = match format.line_spacing {
        LineSpacing::Proportional(f) => format!("{}%", (f * 100.0).round()),
        LineSpacing::AtLeast(l) | LineSpacing::Exact(l) => points(l),
    };
    add("line-height", spacing, differs(|a, b| a.line_spacing != b.line_spacing));
    if format.page_break_before && !base.is_some_and(|b| b.page_break_before) {
        out.push("page-break-before:always".into());
    }
    if format.right_to_left && !base.is_some_and(|b| b.right_to_left) {
        out.push("direction:rtl".into());
    }
    if base.is_none_or(|b| b.shading != format.shading)
        && let Some(fill) = format.shading.fill
    {
        out.push(format!("background-color:{}", hex(fill)));
    }
    if base.is_none_or(|b| b.borders != format.borders) {
        let sides =
            [("top", format.borders.top), ("bottom", format.borders.bottom), ("left", format.borders.start), ("right", format.borders.end)];
        out.extend(sides.into_iter().filter_map(|(side, line)| border(line).map(|b| format!("border-{side}:{b}"))));
    }
    out
}
