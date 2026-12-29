//! `w:rPr`, `w:pPr`, borders and shadings, with the element order the schema requires.

use crate::names::{self, name};
use crate::values::hex_out;
use crate::xml::Element;
use rt_core::{Color, Length};
use rt_document::{Alignment, Border, BorderStyle, Borders, CharProps, LineSpacing, ParaProps, Shading, TabStop, VerticalPosition};

pub(super) fn val(element: &str, value: impl ToString) -> Element {
    Element::new(element).with("w:val", value)
}

/// An on/off element; `false` must be said to override a style.
pub(super) fn flag(element: &str, on: bool) -> Element {
    if on { Element::new(element) } else { val(element, "0") }
}

pub(super) fn color_name(color: Option<Color>) -> String {
    color.map_or_else(|| "auto".into(), hex_out)
}

/// `element` is the side name; line widths are eighths of a point.
pub(super) fn border(element: &str, b: &Border) -> Element {
    let style = if b.style == BorderStyle::None { "nil" } else { name(names::BORDERS, &b.style).unwrap_or("single") };
    let eighths = (b.width.to_pt() * 8.0 / crate::values::border_lines(b.style)).round().clamp(0.0, 255.0);
    val(element, style)
        .with("w:sz", eighths)
        .with("w:space", b.padding.to_pt().round().clamp(0.0, 31.0))
        .with("w:color", color_name(b.color))
}

/// Sides in schema order; `sides` gives the element names for top, start, bottom, end, inside.
pub(super) fn borders(element: &str, b: &Borders, sides: [&str; 6]) -> Element {
    let mut out = Element::new(element);
    for (side, value) in sides.iter().zip([b.top, b.start, b.bottom, b.end, b.inside_horizontal, b.inside_vertical]) {
        if let Some(value) = value.filter(|_| !side.is_empty()) {
            out.push(border(side, &value));
        }
    }
    out
}

pub(super) fn shading(s: &Shading) -> Element {
    let pattern = match s.pattern {
        0 => "clear".to_owned(),
        100.. => "solid".to_owned(),
        // Only these steps exist.
        p => {
            let steps: [u8; 23] = [5, 10, 12, 15, 20, 25, 30, 35, 37, 40, 45, 50, 55, 60, 62, 65, 70, 75, 80, 85, 87, 90, 95];
            format!("pct{}", steps.iter().min_by_key(|s| s.abs_diff(p)).copied().unwrap_or(50))
        }
    };
    val("w:shd", pattern).with("w:color", color_name(s.foreground)).with("w:fill", color_name(s.fill))
}

fn half_points(size: Length) -> i64 {
    (size.to_pt() * 2.0).round() as i64
}

fn fonts(c: &CharProps) -> Element {
    let mut e = Element::new("w:rFonts");
    if let Some(font) = &c.font {
        e = e.with("w:ascii", font).with("w:hAnsi", font);
    }
    if let Some(font) = &c.font_asian {
        e = e.with("w:eastAsia", font);
    }
    if let Some(font) = &c.font_complex {
        e = e.with("w:cs", font);
    }
    e
}

/// Highlighter pens have sixteen colours; any other colour is a background shade.
fn background(c: &CharProps) -> (Option<Element>, Option<Element>) {
    match c.highlight {
        None => (None, None),
        Some(None) => (Some(val("w:highlight", "none")), None),
        Some(Some(color)) => match name(names::HIGHLIGHTS, &color) {
            Some(n) => (Some(val("w:highlight", n)), None),
            None => (None, Some(shading(&Shading { fill: Some(color), foreground: None, pattern: 0 }))),
        },
    }
}

fn underline(u: &rt_document::Underline) -> Element {
    let mut style = name(names::UNDERLINES, &u.style).unwrap_or("single");
    if u.words_only && style == "single" {
        style = "words";
    }
    let e = val("w:u", style);
    match u.color {
        Some(color) => e.with("w:color", hex_out(color)),
        None => e,
    }
}

/// `size` is the effective font size, against which a raised position is measured.
pub(super) fn run_properties(c: &CharProps, style: Option<&str>, size: Length) -> Element {
    let mut r = Element::new("w:rPr");
    let mut add = |e: Option<Element>| r.children.extend(e.map(crate::xml::Node::Element));
    add(style.map(|s| val("w:rStyle", s)));
    add(Some(fonts(c)).filter(|f| !f.attrs.is_empty()));
    add(c.bold.map(|v| flag("w:b", v)));
    add(c.bold.map(|v| flag("w:bCs", v)));
    add(c.italic.map(|v| flag("w:i", v)));
    add(c.italic.map(|v| flag("w:iCs", v)));
    add(c.all_caps.map(|v| flag("w:caps", v)));
    add(c.small_caps.map(|v| flag("w:smallCaps", v)));
    add(c.strike.map(|v| flag("w:strike", v)));
    add(c.double_strike.map(|v| flag("w:dstrike", v)));
    add(c.outline.map(|v| flag("w:outline", v)));
    add(c.shadow.map(|v| flag("w:shadow", v)));
    add(c.hidden.map(|v| flag("w:vanish", v)));
    add(c.color.map(|v| val("w:color", color_name(v))));
    add(c.spacing.map(|v| val("w:spacing", v.to_twips())));
    add(c.scale.map(|v| val("w:w", (v * 100.0).round().clamp(1.0, 600.0))));
    add(c.kerning.map(|v| val("w:kern", if v { 2 } else { 0 })));
    if let Some(VerticalPosition::Custom { raise, .. }) = c.position {
        add(Some(val("w:position", (raise * size.to_pt() * 2.0).round())));
    }
    add(c.size.map(|v| val("w:sz", half_points(v))));
    add(c.size.map(|v| val("w:szCs", half_points(v))));
    let (highlight, shade) = background(c);
    add(highlight);
    add(c.underline.as_ref().map(underline));
    add(shade);
    add(match c.position {
        Some(VerticalPosition::Superscript) => Some(val("w:vertAlign", "superscript")),
        Some(VerticalPosition::Subscript) => Some(val("w:vertAlign", "subscript")),
        Some(VerticalPosition::Baseline) => Some(val("w:vertAlign", "baseline")),
        _ => None,
    });
    add(c.language.as_ref().map(|l| val("w:lang", &l.0)));
    r
}

fn tab(t: &TabStop) -> Element {
    let mut e = val("w:tab", name(names::TABS, &t.align).unwrap_or("left"));
    if let Some(leader) = name(names::LEADERS, &t.leader).filter(|l| *l != "none") {
        e = e.with("w:leader", leader);
    }
    e.with("w:pos", t.position.to_twips())
}

fn spacing(p: &ParaProps) -> Element {
    let mut e = Element::new("w:spacing");
    if let Some(v) = p.space_before {
        e = e.with("w:before", v.to_twips().max(0));
    }
    if let Some(v) = p.space_after {
        e = e.with("w:after", v.to_twips().max(0));
    }
    match p.line_spacing {
        Some(LineSpacing::Proportional(f)) => e.with("w:line", (f * 240.0).round()).with("w:lineRule", "auto"),
        Some(LineSpacing::AtLeast(l)) => e.with("w:line", l.to_twips()).with("w:lineRule", "atLeast"),
        Some(LineSpacing::Exact(l)) => e.with("w:line", l.to_twips()).with("w:lineRule", "exact"),
        None => e,
    }
}

fn indents(p: &ParaProps) -> Element {
    let mut e = Element::new("w:ind");
    if let Some(v) = p.indent_start {
        e = e.with("w:left", v.to_twips());
    }
    if let Some(v) = p.indent_end {
        e = e.with("w:right", v.to_twips());
    }
    match p.indent_first {
        Some(v) if v < Length::ZERO => e.with("w:hanging", -v.to_twips()),
        Some(v) => e.with("w:firstLine", v.to_twips()),
        None => e,
    }
}

fn alignment(a: Alignment) -> &'static str {
    match a {
        Alignment::Start => "left",
        Alignment::Center => "center",
        Alignment::End => "right",
        Alignment::Justify => "both",
        Alignment::Distribute => "distribute",
    }
}

/// What sits around the plain properties in a `w:pPr`.
#[derive(Default)]
pub(super) struct ParagraphExtras {
    pub style: Option<String>,
    pub frame: Option<Element>,
    pub numbering: Option<Element>,
    pub mark: Option<Element>,
    pub section: Option<Element>,
    pub change: Option<Element>,
}

pub(super) fn paragraph_properties(p: &ParaProps, extras: ParagraphExtras) -> Element {
    let mut out = Element::new("w:pPr");
    let mut add = |e: Option<Element>| out.children.extend(e.map(crate::xml::Node::Element));
    add(extras.style.map(|s| val("w:pStyle", s)));
    add(p.keep_with_next.map(|v| flag("w:keepNext", v)));
    add(p.keep_together.map(|v| flag("w:keepLines", v)));
    add(p.page_break_before.map(|v| flag("w:pageBreakBefore", v)));
    add(extras.frame);
    add(p.orphans.or(p.widows).map(|_| flag("w:widowControl", p.orphans.unwrap_or(0) + p.widows.unwrap_or(0) > 0)));
    add(extras.numbering);
    let sides = ["w:top", "w:left", "w:bottom", "w:right", "w:between", ""];
    add(p.borders.map(|b| borders("w:pBdr", &b, sides)));
    add(p.shading.as_ref().map(shading));
    add(p.tabs.as_ref().filter(|t| !t.is_empty()).map(|t| {
        let mut e = Element::new("w:tabs");
        t.iter().for_each(|t| e.push(tab(t)));
        e
    }));
    add(p.hyphenate.map(|v| flag("w:suppressAutoHyphens", !v)));
    add(p.right_to_left.map(|v| flag("w:bidi", v)));
    add(Some(spacing(p)).filter(|e| !e.attrs.is_empty()));
    add(Some(indents(p)).filter(|e| !e.attrs.is_empty()));
    add(p.contextual_spacing.map(|v| flag("w:contextualSpacing", v)));
    add(p.alignment.map(|a| val("w:jc", alignment(a))));
    add(p.outline_level.map(|l| val("w:outlineLvl", if l == 0 { 9 } else { l.min(9) - 1 })));
    add(extras.mark.filter(|m| !m.children.is_empty()));
    add(extras.section);
    add(extras.change);
    out
}
