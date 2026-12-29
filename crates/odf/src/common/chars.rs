//! `style:text-properties` to [`CharProps`] and back.

use crate::common::units::{color, length, number, parse_length, parse_percent, percent};
use crate::common::xml::Element;
use rt_core::{Color, Language, Length};
use rt_document::{CharProps, Underline, UnderlineStyle, VerticalPosition};
use std::collections::BTreeMap;

/// Declared font faces: face name to family.
pub type Fonts = BTreeMap<String, String>;

/// Longest font name or language tag kept.
const MAX_NAME: usize = 200;

pub fn clip(text: &str) -> String {
    text.chars().take(MAX_NAME).collect()
}

fn flag(value: Option<&str>, on: &str, off: &str) -> Option<bool> {
    let v = value?;
    if v == on { Some(true) } else { (v == off).then_some(false) }
}

fn font(e: &Element, fonts: &Fonts, name: &str, family: &str) -> Option<String> {
    // LibreOffice ignores a face that the file does not declare.
    let face = e.attr(name).and_then(|n| fonts.get(n)).map(String::as_str);
    let value = face.or_else(|| e.attr(family))?;
    Some(clip(value.split(',').next().unwrap_or(value).trim().trim_matches('\'')))
}

/// `parent_size` resolves relative font sizes.
pub fn read(e: &Element, fonts: &Fonts, parent_size: Length) -> CharProps {
    let mut p = CharProps { font: font(e, fonts, "style:font-name", "fo:font-family"), ..CharProps::default() };
    p.font_asian = font(e, fonts, "style:font-name-asian", "style:font-family-asian").filter(|f| p.font.as_ref() != Some(f));
    p.font_complex = font(e, fonts, "style:font-name-complex", "style:font-family-complex").filter(|f| p.font.as_ref() != Some(f));
    p.size = e.attr("fo:font-size").and_then(|v| {
        parse_length(v).or_else(|| parse_percent(v).map(|share| parent_size.scale(share))).filter(|s| s.0 > 0 && s.to_pt() <= 4000.0)
    });
    p.bold = e.attr("fo:font-weight").map(|v| v == "bold" || v.parse::<u16>().is_ok_and(|w| w >= 600));
    p.italic = e.attr("fo:font-style").map(|v| v != "normal");
    p.underline = underline(e);
    let through = e.attr("style:text-line-through-style");
    match e.attr("style:text-line-through-type") {
        Some("double") => p.double_strike = Some(through != Some("none")),
        Some("single") if through == Some("none") => p.double_strike = Some(false),
        _ => p.strike = through.map(|v| v != "none"),
    }
    p.color = match (e.attr("style:use-window-font-color"), e.attr("fo:color").and_then(Color::from_hex)) {
        (Some("true"), _) => Some(None),
        (_, c) => c.map(Some),
    };
    p.highlight = match e.attr("fo:background-color") {
        Some("transparent") => Some(None),
        v => v.and_then(Color::from_hex).map(Some),
    };
    p.position = e.attr("style:text-position").and_then(position);
    p.small_caps = flag(e.attr("fo:font-variant"), "small-caps", "normal");
    p.all_caps = flag(e.attr("fo:text-transform"), "uppercase", "none");
    p.hidden = e.attr("text:display").map(|v| v == "none");
    p.outline = flag(e.attr("style:text-outline"), "true", "false");
    p.shadow = e.attr("fo:text-shadow").map(|v| v != "none");
    p.spacing = e.attr("fo:letter-spacing").and_then(|v| if v == "normal" { Some(Length::ZERO) } else { parse_length(v) });
    p.scale = e.attr("style:text-scale").and_then(parse_percent).filter(|s| *s > 0.0);
    p.kerning = flag(e.attr("style:letter-kerning"), "true", "false");
    p.language = language(e);
    p
}

fn language(e: &Element) -> Option<Language> {
    let parts = ["fo:language", "fo:script", "fo:country"].map(|a| e.attr(a).filter(|v| *v != "none" && !v.is_empty()));
    parts[0]?;
    Some(Language(clip(&parts.into_iter().flatten().collect::<Vec<_>>().join("-"))))
}

fn position(value: &str) -> Option<VerticalPosition> {
    let mut words = value.split_whitespace();
    let (raise, scale) = (words.next()?, words.next());
    let scale = scale.and_then(parse_percent).unwrap_or(1.0);
    Some(match raise {
        "super" if scale == 0.58 => VerticalPosition::Superscript,
        "sub" if scale == 0.58 => VerticalPosition::Subscript,
        "super" => VerticalPosition::Custom { raise: 0.33, scale },
        "sub" => VerticalPosition::Custom { raise: -0.33, scale },
        r => match parse_percent(r)? {
            r if r == 0.0 && scale == 1.0 => VerticalPosition::Baseline,
            raise => VerticalPosition::Custom { raise, scale },
        },
    })
}

const UNDERLINES: &[(UnderlineStyle, &str)] = &[
    (UnderlineStyle::Single, "solid"),
    (UnderlineStyle::Dotted, "dotted"),
    (UnderlineStyle::Dashed, "dash"),
    (UnderlineStyle::LongDash, "long-dash"),
    (UnderlineStyle::DotDash, "dot-dash"),
    (UnderlineStyle::DotDotDash, "dot-dot-dash"),
    (UnderlineStyle::Wave, "wave"),
];

fn underline(e: &Element) -> Option<Underline> {
    let name = e.attr("style:text-underline-style")?;
    let mut style = UNDERLINES.iter().find(|(_, n)| *n == name).map_or(UnderlineStyle::None, |(s, _)| *s);
    if style == UnderlineStyle::Single {
        if e.attr("style:text-underline-type") == Some("double") {
            style = UnderlineStyle::Double
        } else if matches!(e.attr("style:text-underline-width"), Some("bold" | "thick")) {
            style = UnderlineStyle::Thick
        }
    }
    Some(Underline {
        style,
        color: e.attr("style:text-underline-color").and_then(Color::from_hex),
        words_only: e.attr("style:text-underline-mode") == Some("skip-white-space"),
    })
}

/// The `style:text-properties` element for `p`; bare when nothing is set.
pub fn write(p: &CharProps) -> Element {
    let mut e = Element::new("style:text-properties");
    let mut set = |name: &str, value: String| e.set(name, value);
    for (suffix, value) in [("", &p.font), ("-asian", &p.font_asian), ("-complex", &p.font_complex)] {
        if let Some(f) = value {
            set(&format!("style:font-name{suffix}"), f.clone())
        }
    }
    // Asian and complex text must look like the rest in other programs.
    let scripts = ["fo:font-size", "style:font-size-asian", "style:font-size-complex"];
    if let Some(s) = p.size {
        scripts.iter().for_each(|a| set(a, format!("{}pt", number(s.to_pt(), 5))))
    }
    for (value, names, on) in [
        (p.bold, ["fo:font-weight", "style:font-weight-asian", "style:font-weight-complex"], "bold"),
        (p.italic, ["fo:font-style", "style:font-style-asian", "style:font-style-complex"], "italic"),
    ] {
        if let Some(v) = value {
            names.iter().for_each(|a| set(a, if v { on } else { "normal" }.into()))
        }
    }
    if let Some(u) = p.underline {
        let name = match u.style {
            UnderlineStyle::None => "none",
            UnderlineStyle::Double | UnderlineStyle::Thick => "solid",
            s => UNDERLINES.iter().find(|(x, _)| *x == s).map_or("solid", |(_, n)| n),
        };
        set("style:text-underline-style", name.into());
        if u.style != UnderlineStyle::None {
            set("style:text-underline-type", if u.style == UnderlineStyle::Double { "double" } else { "single" }.into());
            set("style:text-underline-width", if u.style == UnderlineStyle::Thick { "bold" } else { "auto" }.into());
            set("style:text-underline-color", u.color.map_or("font-color".into(), color));
            set("style:text-underline-mode", if u.words_only { "skip-white-space" } else { "continuous" }.into());
        }
    }
    if let Some(v) = p.double_strike {
        set("style:text-line-through-style", if v || p.strike == Some(true) { "solid" } else { "none" }.into());
        set("style:text-line-through-type", if v { "double" } else { "single" }.into());
    } else if let Some(v) = p.strike {
        set("style:text-line-through-style", if v { "solid" } else { "none" }.into());
    }
    match p.color {
        Some(Some(c)) => {
            set("fo:color", color(c));
            set("style:use-window-font-color", "false".into())
        }
        Some(None) => set("style:use-window-font-color", "true".into()),
        None => {}
    }
    if let Some(h) = p.highlight {
        set("fo:background-color", h.map_or("transparent".into(), color))
    }
    if let Some(v) = p.position {
        let text = match v {
            VerticalPosition::Baseline => "0% 100%".into(),
            VerticalPosition::Superscript => "super 58%".into(),
            VerticalPosition::Subscript => "sub 58%".into(),
            VerticalPosition::Custom { raise, scale } => format!("{} {}", percent(raise), percent(scale)),
        };
        set("style:text-position", text)
    }
    for (value, name, on, off) in [
        (p.small_caps, "fo:font-variant", "small-caps", "normal"),
        (p.all_caps, "fo:text-transform", "uppercase", "none"),
        (p.hidden, "text:display", "none", "true"),
        (p.outline, "style:text-outline", "true", "false"),
        (p.shadow, "fo:text-shadow", "1pt 1pt", "none"),
        (p.kerning, "style:letter-kerning", "true", "false"),
    ] {
        if let Some(v) = value {
            set(name, if v { on } else { off }.into())
        }
    }
    if let Some(s) = p.spacing {
        set("fo:letter-spacing", length(s))
    }
    if let Some(s) = p.scale {
        set("style:text-scale", percent(s))
    }
    if let Some(l) = &p.language {
        let mut parts = l.0.split('-');
        set("fo:language", parts.next().unwrap_or_default().into());
        let mut country = "none";
        for part in parts {
            if part.len() == 4 { set("fo:script", part.into()) } else { country = part }
        }
        set("fo:country", country.into());
    }
    e
}
