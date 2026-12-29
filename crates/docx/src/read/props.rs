//! `w:rPr`, `w:pPr` and the borders and shadings they share with tables and pages.

use crate::drawingml::{Theme, tint_shade};
use crate::names::{self, variant};
use crate::values::{self, half_points, hex, int, on, share, twips};
use crate::xml::Element;
use rt_core::{Color, Language, Length};
use rt_document::{
    Alignment, Border, BorderStyle, Borders, CharProps, LineSpacing, ParaProps, Shading, TabAlign, TabLeader, TabStop, Underline,
    UnderlineStyle, VerticalPosition,
};

/// A colour attribute with its theme reference; `None` when automatic or absent.
pub(super) fn color(e: &Element, plain: &str, theme_key: &str, tint: &str, shade: &str, theme: &Theme) -> Option<Color> {
    let from_theme = e.attr(theme_key).and_then(|n| theme.color(n)).map(|c| tint_shade(c, e.attr(tint), e.attr(shade)));
    from_theme.or_else(|| e.attr(plain).and_then(hex))
}

fn text_color(e: &Element, theme: &Theme) -> Option<Color> {
    color(e, "w:val", "w:themeColor", "w:themeTint", "w:themeShade", theme)
}

pub(super) fn shading(e: &Element, theme: &Theme) -> Shading {
    let pattern = match e.val().unwrap_or("clear") {
        "clear" | "nil" => 0,
        "solid" => 100,
        v => v.strip_prefix("pct").and_then(int).map_or(50, |p| p.clamp(0, 100) as u8),
    };
    Shading {
        fill: color(e, "w:fill", "w:themeFill", "w:themeFillTint", "w:themeFillShade", theme),
        foreground: color(e, "w:color", "w:themeColor", "w:themeTint", "w:themeShade", theme),
        pattern,
    }
}

/// One side of a border element such as `w:top`.
pub(super) fn border(e: &Element, theme: &Theme) -> Border {
    let style = variant(names::BORDERS, e.val().unwrap_or("single")).unwrap_or(BorderStyle::Single);
    let width = e.attr("w:sz").and_then(values::number).unwrap_or(4.0).clamp(0.0, 4000.0);
    let space = e.attr("w:space").and_then(values::number).unwrap_or(0.0).clamp(0.0, 4000.0);
    Border {
        style,
        width: Length::pt(width / 8.0 * values::border_lines(style)),
        color: color(e, "w:color", "w:themeColor", "w:themeTint", "w:themeShade", theme),
        padding: Length::pt(space),
    }
}

/// The sides of `w:pBdr`, `w:tblBorders` or `w:tcBorders`.
pub(super) fn borders(e: &Element, theme: &Theme) -> Borders {
    let side = |names: &[&str]| names.iter().find_map(|n| e.child(n)).map(|s| border(s, theme));
    Borders {
        top: side(&["w:top"]),
        end: side(&["w:end", "w:right"]),
        bottom: side(&["w:bottom"]),
        start: side(&["w:start", "w:left"]),
        inside_horizontal: side(&["w:insideH", "w:between"]),
        inside_vertical: side(&["w:insideV"]),
    }
}

fn underline(e: &Element, theme: &Theme) -> Underline {
    let name = e.val().unwrap_or("single");
    Underline {
        style: variant(names::UNDERLINES, name).unwrap_or(UnderlineStyle::Single),
        color: color(e, "w:color", "w:themeColor", "w:themeTint", "w:themeShade", theme),
        words_only: name == "words",
    }
}

fn fonts(e: &Element, theme: &Theme, out: &mut CharProps) {
    let face = |direct: &str, themed: &str| {
        e.attr(themed).and_then(|n| theme.font(n)).or_else(|| e.attr(direct)).filter(|f| !f.is_empty()).map(str::to_owned)
    };
    out.font = face("w:ascii", "w:asciiTheme").or_else(|| face("w:hAnsi", "w:hAnsiTheme"));
    out.font_asian = face("w:eastAsia", "w:eastAsiaTheme");
    out.font_complex = face("w:cs", "w:cstheme");
}

/// Character formatting and the character style identifier of the file.
pub(super) fn char_props<'a>(rpr: &'a Element, theme: &Theme) -> (CharProps, Option<&'a str>) {
    let (mut p, mut style, mut highlight, mut fill) = (CharProps::default(), None, None, None);
    for e in rpr.elements() {
        let flag = Some(on(e.val()));
        match e.name.as_str() {
            "w:rStyle" => style = e.val(),
            "w:rFonts" => fonts(e, theme, &mut p),
            "w:b" => p.bold = flag,
            "w:i" => p.italic = flag,
            "w:caps" => p.all_caps = flag,
            "w:smallCaps" => p.small_caps = flag,
            "w:strike" => p.strike = flag,
            "w:dstrike" => p.double_strike = flag,
            "w:outline" => p.outline = flag,
            "w:shadow" => p.shadow = flag,
            "w:vanish" => p.hidden = flag,
            "w:color" => p.color = Some(text_color(e, theme)),
            "w:spacing" => p.spacing = e.val().and_then(twips),
            "w:w" => p.scale = e.val().and_then(|v| share(v, 100.0)).filter(|v| *v > 0.0),
            "w:kern" => p.kerning = e.val().and_then(values::number).map(|v| v > 0.0),
            "w:sz" => p.size = e.val().and_then(half_points),
            "w:u" => p.underline = Some(underline(e, theme)),
            "w:highlight" => highlight = e.val().map(|v| variant(names::HIGHLIGHTS, v)),
            "w:shd" => fill = shading(e, theme).fill,
            "w:vertAlign" => {
                p.position = Some(match e.val() {
                    Some("superscript") => VerticalPosition::Superscript,
                    Some("subscript") => VerticalPosition::Subscript,
                    _ => VerticalPosition::Baseline,
                })
            }
            "w:lang" => p.language = e.val().map(|v| Language(v.into())),
            _ => {}
        }
    }
    p.highlight = highlight.or(fill.map(Some));
    (p, style)
}

/// Half points of `w:position`, resolved against the font size by the caller.
pub(super) fn raise(rpr: &Element) -> Option<Length> {
    rpr.child_val("w:position").and_then(half_points).filter(|v| v.0 != 0)
}

fn tab(e: &Element) -> Option<TabStop> {
    Some(TabStop {
        position: e.attr("w:pos").and_then(twips)?,
        align: variant(names::TABS, e.val()?).unwrap_or(TabAlign::Start),
        leader: e.attr("w:leader").and_then(|v| variant(names::LEADERS, v)).unwrap_or(TabLeader::None),
    })
}

fn spacing(e: &Element, p: &mut ParaProps) {
    // Word replaces the value by about one line when "auto" spacing is asked (as in HTML).
    let side = |value: &str, auto: &str| {
        if e.attr(auto).is_some_and(|v| on(Some(v))) { Some(Length::pt(14.0)) } else { e.attr(value).and_then(twips) }
    };
    p.space_before = side("w:before", "w:beforeAutospacing");
    p.space_after = side("w:after", "w:afterAutospacing");
    if let Some(line) = e.attr("w:line") {
        p.line_spacing = match e.attr("w:lineRule") {
            Some("exact") => twips(line).map(LineSpacing::Exact),
            Some("atLeast") => twips(line).map(LineSpacing::AtLeast),
            _ => share(line, 240.0).map(LineSpacing::Proportional),
        };
    }
}

fn indents(e: &Element, p: &mut ParaProps) {
    let get = |names: [&str; 2]| names.iter().find_map(|n| e.attr(n)).and_then(twips);
    p.indent_start = get(["w:start", "w:left"]);
    p.indent_end = get(["w:end", "w:right"]);
    p.indent_first = get(["w:hanging", "w:hanging"]).map(|v| -v).or_else(|| get(["w:firstLine", "w:firstLine"]));
}

fn alignment(value: &str) -> Alignment {
    match value {
        "center" => Alignment::Center,
        "right" | "end" => Alignment::End,
        "both" | "lowKashida" | "mediumKashida" | "highKashida" => Alignment::Justify,
        "distribute" | "thaiDistribute" => Alignment::Distribute,
        _ => Alignment::Start,
    }
}

/// Paragraph formatting; the style, numbering and section of `w:pPr` are read by the caller.
pub(super) fn para_props(ppr: &Element, theme: &Theme) -> ParaProps {
    let mut p = ParaProps::default();
    for e in ppr.elements() {
        let flag = Some(on(e.val()));
        match e.name.as_str() {
            "w:keepNext" => p.keep_with_next = flag,
            "w:keepLines" => p.keep_together = flag,
            "w:pageBreakBefore" => p.page_break_before = flag,
            "w:contextualSpacing" => p.contextual_spacing = flag,
            "w:bidi" => p.right_to_left = flag,
            "w:suppressAutoHyphens" => p.hyphenate = Some(!on(e.val())),
            "w:widowControl" => {
                let lines = if on(e.val()) { 2 } else { 0 };
                (p.orphans, p.widows) = (Some(lines), Some(lines));
            }
            // An empty element says nothing: the borders of the style stay.
            "w:pBdr" if e.elements().next().is_some() => p.borders = Some(borders(e, theme)),
            "w:shd" => p.shading = Some(shading(e, theme)),
            "w:tabs" => p.tabs = Some(e.elements().filter_map(tab).take(64).collect()),
            "w:spacing" => spacing(e, &mut p),
            "w:ind" => indents(e, &mut p),
            "w:jc" => p.alignment = e.val().map(alignment),
            "w:outlineLvl" => p.outline_level = e.val().and_then(int).map(|v| if (0..9).contains(&v) { v as u8 + 1 } else { 0 }),
            _ => {}
        }
    }
    p
}
