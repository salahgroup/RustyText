//! `style:paragraph-properties` to [`ParaProps`] and back.

use crate::common::borders::{self, has_borders};
use crate::common::units::{length, parse_length, parse_percent, percent};
use crate::common::xml::Element;
use rt_core::Length;
use rt_document::{Alignment, Borders, DropCap, LineSpacing, ParaProps, TabAlign, TabLeader, TabStop};

const MAX_TABS: usize = 100;

fn keep(value: Option<&str>) -> Option<bool> {
    value.map(|v| v == "always")
}

/// Properties from `style:paragraph-properties` and, for hyphenation, `style:text-properties`.
pub fn read(e: &Element, text: Option<&Element>) -> ParaProps {
    let len = |name: &str| e.attr(name).and_then(parse_length);
    let margin = |side: &str| len(&format!("fo:margin-{side}")).or_else(|| len("fo:margin"));
    let count = |name: &str| e.attr(name).and_then(|v| v.parse::<u8>().ok());
    let mut p = ParaProps {
        alignment: alignment(e),
        indent_start: margin("left"),
        indent_end: margin("right"),
        indent_first: len("fo:text-indent"),
        space_before: margin("top"),
        space_after: margin("bottom"),
        contextual_spacing: e.attr("style:contextual-spacing").map(|v| v == "true"),
        line_spacing: line_spacing(e),
        tabs: e.child("style:tab-stops").map(tabs),
        keep_with_next: keep(e.attr("fo:keep-with-next")),
        keep_together: keep(e.attr("fo:keep-together")),
        page_break_before: e.attr("fo:break-before").filter(|v| *v != "column").map(|v| v == "page"),
        orphans: count("fo:orphans"),
        widows: count("fo:widows"),
        hyphenate: text.and_then(|t| t.attr("fo:hyphenate")).map(|v| v == "true"),
        right_to_left: e.attr("style:writing-mode").filter(|v| *v != "page").map(|v| v.starts_with("rl")),
        borders: None,
        shading: borders::read_shading(e),
        outline_level: None,
        drop_cap: e.child("style:drop-cap").and_then(drop_cap),
    };
    if has_borders(e) {
        let lines = borders::SIDES.map(|s| borders::read(e, s));
        // A side without a line keeps its padding, which LibreOffice applies beside the lines of the others.
        let boxed = lines.iter().any(Option::is_some);
        let [top, end, bottom, start] = std::array::from_fn(|i| {
            let side = borders::SIDES.get(i).copied().unwrap_or_default();
            lines.get(i).copied().flatten().or_else(|| borders::padding_alone(e, side).filter(|_| boxed))
        });
        let mut b = Borders { top, end, bottom, start, ..Borders::default() };
        b.inside_horizontal = borders::read(e, "inside-horizontal").filter(|_| e.attr("rt:border-inside-horizontal").is_some());
        b.inside_vertical = borders::read(e, "inside-vertical").filter(|_| e.attr("rt:border-inside-vertical").is_some());
        p.borders = Some(b);
    }
    p
}

fn alignment(e: &Element) -> Option<Alignment> {
    Some(match e.attr("fo:text-align")? {
        "start" | "left" => Alignment::Start,
        "center" => Alignment::Center,
        "end" | "right" => Alignment::End,
        "justify" if e.attr("fo:text-align-last") == Some("justify") => Alignment::Distribute,
        "justify" => Alignment::Justify,
        _ => return None,
    })
}

fn line_spacing(e: &Element) -> Option<LineSpacing> {
    if let Some(v) = e.attr("style:line-height-at-least") {
        return parse_length(v).map(LineSpacing::AtLeast);
    }
    match e.attr("fo:line-height")? {
        "normal" => Some(LineSpacing::Proportional(1.0)),
        v => parse_length(v).map(LineSpacing::Exact).or_else(|| parse_percent(v).map(LineSpacing::Proportional)),
    }
}

fn drop_cap(e: &Element) -> Option<DropCap> {
    let lines = e.attr("style:lines")?.parse().ok().filter(|l| *l > 1)?;
    let chars = e.attr("style:length").and_then(|v| v.parse().ok()).unwrap_or(1);
    Some(DropCap { lines, chars, distance: e.attr("style:distance").and_then(parse_length).unwrap_or_default() })
}

/// The stops written on this element itself; inherited ones we repeated are left out.
fn tabs(e: &Element) -> Vec<TabStop> {
    let mut out: Vec<TabStop> = e
        .elements()
        .filter(|t| t.attr("rt:inherited").is_none())
        .filter_map(|t| {
            let align = match (t.attr("rt:align"), t.attr("style:type")) {
                (Some("Bar"), _) => TabAlign::Bar,
                (_, Some("center")) => TabAlign::Center,
                (_, Some("right")) => TabAlign::End,
                (_, Some("char")) => TabAlign::Decimal,
                _ => TabAlign::Start,
            };
            // The sign given wins over the style of the line.
            let leader = match (t.attr("style:leader-style"), t.attr("style:leader-text")) {
                (None | Some("none"), None) => TabLeader::None,
                (_, Some("·")) => TabLeader::MiddleDots,
                (_, Some(".")) => TabLeader::Dots,
                (_, Some("-")) => TabLeader::Dashes,
                (_, Some("_")) => TabLeader::Line,
                (Some("dotted"), _) => TabLeader::Dots,
                (Some("dash" | "long-dash"), _) => TabLeader::Dashes,
                (None | Some("none"), _) => TabLeader::None,
                _ => TabLeader::Line,
            };
            Some(TabStop { position: parse_length(t.attr("style:position")?)?, align, leader })
        })
        .take(MAX_TABS)
        .collect();
    for word in e.attr("rt:clear").unwrap_or_default().split(' ').take(MAX_TABS) {
        if let Ok(emu) = word.parse() {
            out.push(TabStop { position: Length(emu), align: TabAlign::Clear, leader: TabLeader::None })
        }
    }
    out
}

fn tab(t: &TabStop, inherited: bool) -> Element {
    let mut e = Element::new("style:tab-stop").with("style:position", length(t.position));
    let kind = match t.align {
        TabAlign::Start | TabAlign::Bar | TabAlign::Clear => "left",
        TabAlign::Center => "center",
        TabAlign::End => "right",
        TabAlign::Decimal => "char",
    };
    e.set("style:type", kind);
    if t.align == TabAlign::Decimal {
        e.set("style:char", ".")
    }
    if t.align == TabAlign::Bar {
        e.set("rt:align", "Bar")
    }
    let leader = match t.leader {
        TabLeader::None => None,
        TabLeader::Dots => Some(("dotted", ".")),
        TabLeader::Dashes => Some(("dash", "-")),
        TabLeader::Line => Some(("solid", "_")),
        TabLeader::MiddleDots => Some(("dotted", "·")),
    };
    if let Some((style, text)) = leader {
        e.set("style:leader-style", style);
        e.set("style:leader-text", text)
    }
    e.opt("rt:inherited", inherited.then_some("true"))
}

/// OpenDocument replaces the whole list of the parent, so the stops inherited from it are repeated.
fn write_tabs(own: &[TabStop], parent: &[TabStop]) -> Element {
    let mut e = Element::new("style:tab-stops");
    let mine = |p: Length| own.iter().any(|t| t.position == p);
    let mut all: Vec<(TabStop, bool)> = own.iter().filter(|t| t.align != TabAlign::Clear).map(|t| (*t, false)).collect();
    all.extend(parent.iter().filter(|t| !mine(t.position)).map(|t| (*t, true)));
    all.sort_by_key(|(t, _)| t.position);
    all.iter().for_each(|(t, inherited)| e.push(tab(t, *inherited)));
    let clear: Vec<String> = own.iter().filter(|t| t.align == TabAlign::Clear).map(|t| t.position.0.to_string()).collect();
    if !clear.is_empty() {
        e.set("rt:clear", clear.join(" "))
    }
    e
}

/// The `style:paragraph-properties` element; `inherited_tabs` are the stops of the parent styles.
/// Hyphenation and the outline level are written by the caller, which owns the other elements.
pub fn write(p: &ParaProps, inherited_tabs: &[TabStop]) -> Element {
    let mut e = Element::new("style:paragraph-properties");
    if let Some(a) = p.alignment {
        let value = match a {
            Alignment::Start => "start",
            Alignment::Center => "center",
            Alignment::End => "end",
            Alignment::Justify | Alignment::Distribute => "justify",
        };
        e.set("fo:text-align", value);
        if a == Alignment::Distribute {
            e.set("fo:text-align-last", "justify");
            e.set("style:justify-single-word", "true")
        }
    }
    for (name, value) in [
        ("fo:margin-left", p.indent_start),
        ("fo:margin-right", p.indent_end),
        ("fo:text-indent", p.indent_first),
        ("fo:margin-top", p.space_before),
        ("fo:margin-bottom", p.space_after),
    ] {
        if let Some(v) = value {
            e.set(name, length(v))
        }
    }
    for (value, name, on, off) in [
        (p.contextual_spacing, "style:contextual-spacing", "true", "false"),
        (p.keep_with_next, "fo:keep-with-next", "always", "auto"),
        (p.keep_together, "fo:keep-together", "always", "auto"),
        (p.page_break_before, "fo:break-before", "page", "auto"),
        (p.right_to_left, "style:writing-mode", "rl-tb", "lr-tb"),
    ] {
        if let Some(v) = value {
            e.set(name, if v { on } else { off })
        }
    }
    match p.line_spacing {
        Some(LineSpacing::Proportional(x)) => e.set("fo:line-height", percent(x)),
        Some(LineSpacing::AtLeast(v)) => e.set("style:line-height-at-least", length(v)),
        Some(LineSpacing::Exact(v)) => e.set("fo:line-height", length(v)),
        None => {}
    }
    if let Some(v) = p.orphans {
        e.set("fo:orphans", v.to_string())
    }
    if let Some(v) = p.widows {
        e.set("fo:widows", v.to_string())
    }
    if let Some(b) = p.borders {
        for (side, border) in borders::SIDES.into_iter().zip([b.top, b.end, b.bottom, b.start]) {
            borders::write(&mut e, side, border)
        }
        for (side, border) in [("inside-horizontal", b.inside_horizontal), ("inside-vertical", b.inside_vertical)] {
            if let Some(x) = border {
                let c = x.color.map_or("-".into(), rt_core::Color::to_hex);
                e.set(&format!("rt:border-{side}"), format!("{:?} {} {c} {}", x.style, x.width.0, x.padding.0))
            }
        }
    }
    if let Some(s) = p.shading {
        borders::write_shading(&mut e, s)
    }
    if let Some(d) = p.drop_cap {
        e.push(
            Element::new("style:drop-cap")
                .with("style:lines", d.lines.to_string())
                .with("style:length", d.chars.to_string())
                .with("style:distance", length(d.distance)),
        )
    }
    if let Some(t) = &p.tabs {
        e.push(write_tabs(t, inherited_tabs))
    }
    e
}
