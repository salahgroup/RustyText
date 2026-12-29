//! The part of CSS that changes how text looks: declarations and simple style sheets.

use rt_core::{Color, Length};
use rt_document::{
    Alignment, Border, BorderStyle, CharProps, LineSpacing, ParaProps, Shading, Underline, UnderlineStyle, VerticalPosition,
};
use scraper::{ElementRef, Selector};
use std::collections::HashMap;

const MAX_RULES: usize = 4_000;
/// Selector tests allowed for one document, so that a huge sheet on a huge page stays quick.
const MAX_MATCHES: usize = 20_000_000;

/// The formatting of an element once the cascade is done. Cloned from parent to child.
#[derive(Clone, Default)]
pub(crate) struct Look {
    pub chr: CharProps,
    pub para: ParaProps,
    pub preformatted: bool,
    pub hidden: bool,
    pub bordered: bool,
    pub fill: Option<Color>,
    /// Word's `mso-list`: list number and level from 0.
    pub list: Option<(u32, u8)>,
    pub list_ignore: bool,
    pub list_type: Option<String>,
    pub width: Option<Length>,
    pub height: Option<Length>,
}

impl Look {
    /// What a child starts from: boxes, margins and the like are not inherited.
    pub fn child(&self) -> Self {
        let para = ParaProps {
            alignment: self.para.alignment,
            line_spacing: self.para.line_spacing,
            right_to_left: self.para.right_to_left,
            ..ParaProps::default()
        };
        Self { chr: self.chr.clone(), para, preformatted: self.preformatted, hidden: self.hidden, ..Self::default() }
    }
}

/// `name: value` pairs, names in lower case.
pub(crate) fn declarations(text: &str) -> impl Iterator<Item = (String, &str)> {
    let mut quote = None;
    text.split(move |c| match (quote, c) {
        (None, '"' | '\'') => {
            quote = Some(c);
            false
        }
        (Some(q), c) if q == c => {
            quote = None;
            false
        }
        (None, ';') => true,
        _ => false,
    })
    .filter_map(|d| d.split_once(':'))
    .map(|(n, v)| (n.trim().to_ascii_lowercase(), v.trim().trim_end_matches("!important").trim()))
}

/// Reads a length; `em` is the size that `em` and `%` refer to.
pub(crate) fn length(value: &str, em: Length) -> Option<Length> {
    let value = value.trim().to_ascii_lowercase();
    let split = value.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+'))).unwrap_or(value.len());
    let (number, unit) = value.split_at_checked(split)?;
    let n: f64 = number.parse().ok()?;
    let points = match unit.trim() {
        "pt" => n,
        "px" | "" => n * 0.75,
        "in" => n * 72.0,
        "cm" => n * 72.0 / 2.54,
        "mm" => n * 72.0 / 25.4,
        "pc" => n * 12.0,
        "em" | "rem" => n * em.to_pt(),
        "%" => n * em.to_pt() / 100.0,
        _ => return None,
    };
    (points.abs() < 20_000.0).then(|| Length::pt(points))
}

/// `#rgb`, `#rrggbb`, `rgb()`, `rgba()` or a named colour. `None` for transparent and unknown values.
pub(crate) fn color(value: &str) -> Option<Color> {
    let value = value.trim().to_ascii_lowercase();
    if let Some(hex) = value.strip_prefix('#') {
        return match hex.len() {
            3 => Color::from_hex(&hex.chars().flat_map(|c| [c, c]).collect::<String>()),
            _ => Color::from_hex(hex.get(..6)?),
        };
    }
    if let Some(rest) = value.strip_prefix("rgb") {
        let inside = rest.trim_start_matches('a').trim_start().strip_prefix('(')?.split(')').next()?;
        let mut parts = inside.split([',', ' ', '/']).filter(|p| !p.is_empty()).map(|p| match p.strip_suffix('%') {
            Some(p) => p.parse::<f64>().map(|v| v * 2.55),
            None => p.parse::<f64>(),
        });
        let mut channel = || parts.next()?.ok().map(|v| v.round().clamp(0.0, 255.0) as u8);
        let c = Color::rgb(channel()?, channel()?, channel()?);
        return match parts.next() {
            Some(Ok(0.0)) => None,
            _ => Some(c),
        };
    }
    match value.as_str() {
        "windowtext" => Some(Color::BLACK),
        name => cssparser::color::parse_named_color(name).ok().map(|(r, g, b)| Color::rgb(r, g, b)),
    }
}

fn font_family(value: &str) -> Option<String> {
    let first = value.split(',').next()?.trim().trim_matches(['"', '\'']).trim();
    let name = match first.to_ascii_lowercase().as_str() {
        "" | "inherit" | "initial" => return None,
        "serif" => "Liberation Serif",
        "sans-serif" | "system-ui" | "-apple-system" => "Liberation Sans",
        "monospace" => "Liberation Mono",
        _ => first,
    };
    Some(name.chars().filter(|c| !c.is_control()).take(100).collect())
}

fn font_size(value: &str, parent: Length) -> Option<Length> {
    let named = match value {
        "xx-small" => 7.0,
        "x-small" => 7.5,
        "small" => 10.0,
        "medium" => 12.0,
        "large" => 13.5,
        "x-large" => 18.0,
        "xx-large" => 24.0,
        "smaller" => parent.to_pt() / 1.2,
        "larger" => parent.to_pt() * 1.2,
        _ => return length(value, parent).filter(|l| l.0 > 0),
    };
    Some(Length::pt(named))
}

fn underline_style(value: &str) -> UnderlineStyle {
    match value {
        "double" => UnderlineStyle::Double,
        "dotted" => UnderlineStyle::Dotted,
        "dashed" => UnderlineStyle::Dashed,
        "wavy" => UnderlineStyle::Wave,
        _ => UnderlineStyle::Single,
    }
}

fn decoration(look: &mut Look, value: &str) {
    let words: Vec<&str> = value.split_whitespace().collect();
    if words.contains(&"none") {
        look.chr.underline = Some(Underline { style: UnderlineStyle::None, color: None, words_only: false });
        look.chr.strike = Some(false);
    }
    if words.contains(&"underline") {
        let style = words.iter().map(|w| underline_style(w)).find(|&s| s != UnderlineStyle::Single).unwrap_or(UnderlineStyle::Single);
        look.chr.underline = Some(Underline { style, color: words.iter().find_map(|w| color(w)), words_only: false });
    }
    if words.contains(&"line-through") {
        look.chr.strike = Some(true);
    }
}

fn border(value: &str) -> Option<Border> {
    let words: Vec<&str> = value.split_whitespace().collect();
    let style = words.iter().find_map(|w| match *w {
        "solid" => Some(BorderStyle::Single),
        "double" => Some(BorderStyle::Double),
        "dotted" => Some(BorderStyle::Dotted),
        "dashed" => Some(BorderStyle::Dashed),
        "inset" => Some(BorderStyle::Inset),
        "outset" => Some(BorderStyle::Outset),
        "groove" => Some(BorderStyle::Groove),
        "ridge" => Some(BorderStyle::Ridge),
        _ => None,
    })?;
    let width = words.iter().find_map(|w| length(w, Length::pt(12.0))).unwrap_or(Length::pt(0.75));
    (width.0 > 0).then(|| Border { style, width, color: words.iter().find_map(|w| color(w)), padding: Length::ZERO })
}

fn margins(look: &mut Look, value: &str, em: Length) {
    let all: Vec<Option<Length>> = value.split_whitespace().take(4).map(|v| length(v, em)).collect();
    let Some(&top) = all.first() else { return };
    let right = all.get(1).copied().unwrap_or(top);
    look.para.space_before = top.or(look.para.space_before);
    look.para.indent_end = right.or(look.para.indent_end);
    look.para.space_after = all.get(2).copied().unwrap_or(top).or(look.para.space_after);
    look.para.indent_start = all.get(3).copied().unwrap_or(right).or(look.para.indent_start);
}

fn mso_list(value: &str) -> Option<(u32, u8)> {
    let mut words = value.split_whitespace();
    let first = words.next()?;
    let level: u8 = words.clone().find_map(|w| w.strip_prefix("level")?.parse().ok())?;
    let list = words.find_map(|w| w.strip_prefix("lfo")?.parse().ok()).or_else(|| first.strip_prefix('l')?.parse().ok())?;
    Some((list, level.clamp(1, 9) - 1))
}

fn keyword_char(look: &mut Look, name: &str, v: &str) {
    match name {
        "font-weight" => look.chr.bold = Some(v.starts_with("bold") || v.parse::<u32>().is_ok_and(|w| w >= 600)),
        "font-style" => look.chr.italic = Some(v.starts_with("italic") || v.starts_with("oblique")),
        "vertical-align" => match v {
            "super" => look.chr.position = Some(VerticalPosition::Superscript),
            "sub" => look.chr.position = Some(VerticalPosition::Subscript),
            "baseline" => look.chr.position = Some(VerticalPosition::Baseline),
            _ => {}
        },
        "font-variant" | "font-variant-caps" => look.chr.small_caps = Some(v.contains("small-caps")),
        "text-transform" => look.chr.all_caps = Some(v == "uppercase"),
        _ => {}
    }
}

/// Applies one declaration; `parent` is the font size of the parent element.
pub(crate) fn apply(look: &mut Look, name: &str, value: &str, parent: Length) {
    let low = value.to_ascii_lowercase();
    let v = low.as_str();
    let em = look.chr.size.unwrap_or(parent);
    let len = || length(value, em);
    match name {
        "font-weight" | "font-style" | "vertical-align" | "font-variant" | "font-variant-caps" | "text-transform" => {
            keyword_char(look, name, v)
        }
        "font-family" => look.chr.font = font_family(value).or(look.chr.font.take()),
        "font-size" => look.chr.size = font_size(v, parent).or(look.chr.size),
        "color" => look.chr.color = color(v).map(Some).or(look.chr.color),
        "background" | "background-color" => {
            look.fill = v.split_whitespace().find_map(color).or_else(|| color(v));
            look.chr.highlight = Some(look.fill);
        }
        "text-decoration" | "text-decoration-line" => decoration(look, v),
        "text-decoration-style" => {
            if let Some(u) = look.chr.underline.as_mut().filter(|u| u.style != UnderlineStyle::None) {
                u.style = underline_style(v)
            }
        }
        "letter-spacing" => look.chr.spacing = len(),
        "text-align" => {
            look.para.alignment = match v {
                "left" | "start" => Some(Alignment::Start),
                "right" | "end" => Some(Alignment::End),
                "center" => Some(Alignment::Center),
                "justify" => Some(Alignment::Justify),
                _ => look.para.alignment,
            }
        }
        "margin" => margins(look, v, em),
        "margin-left" | "margin-inline-start" => look.para.indent_start = len(),
        "margin-right" | "margin-inline-end" => look.para.indent_end = len(),
        "margin-top" => look.para.space_before = len(),
        "margin-bottom" => look.para.space_after = len(),
        "text-indent" => look.para.indent_first = len(),
        "line-height" => {
            let factor = |f: f64| (0.2..=10.0).contains(&f).then(|| LineSpacing::Proportional((f * 100.0).round() / 100.0));
            look.para.line_spacing = match (v.strip_suffix('%'), v.parse::<f64>()) {
                (Some(p), _) => p.parse().ok().and_then(|p: f64| factor(p / 100.0)),
                (None, Ok(f)) => factor(f),
                _ => len().map(LineSpacing::AtLeast),
            }
        }
        "direction" => look.para.right_to_left = Some(v == "rtl"),
        "page-break-before" | "break-before" => look.para.page_break_before = Some(matches!(v, "always" | "page")),
        "border" | "border-top" | "border-bottom" | "border-left" | "border-right" => {
            let line = border(v);
            look.bordered |= line.is_some();
            let mut all = look.para.borders.unwrap_or_default();
            match name {
                "border-top" => all.top = line,
                "border-bottom" => all.bottom = line,
                "border-left" => all.start = line,
                "border-right" => all.end = line,
                _ => (all.top, all.bottom, all.start, all.end) = (line, line, line, line),
            }
            look.para.borders = (all != Default::default()).then_some(all);
        }
        "white-space" => look.preformatted = v.starts_with("pre") || v == "break-spaces",
        "display" => look.hidden |= v == "none",
        "visibility" => look.hidden |= v == "hidden",
        "mso-list" => {
            look.list_ignore |= v == "ignore";
            look.list = mso_list(v).or(look.list);
        }
        "list-style-type" | "list-style" => look.list_type = v.split_whitespace().next().map(str::to_owned),
        "width" => look.width = len(),
        "height" => look.height = len(),
        _ => {}
    }
}

/// The paragraph background that a `background` declaration asks for.
pub(crate) fn shading(look: &Look) -> Option<Shading> {
    look.fill.filter(|&c| c != Color::WHITE).map(|c| Shading { fill: Some(c), ..Shading::default() })
}

struct Rule {
    selector: Selector,
    specificity: u32,
    order: usize,
    body: String,
}

/// Rules indexed by the last class, id or tag of their selector.
#[derive(Default)]
pub(crate) struct Sheet {
    rules: HashMap<String, Vec<Rule>>,
    count: usize,
    matches: std::cell::Cell<usize>,
}

/// The selector's key in the index, and its specificity.
fn index_of(selector: &str) -> (String, u32) {
    let last = selector.split([' ', '>', '+', '~']).rfind(|s| !s.is_empty()).unwrap_or("*");
    let key = match (last.rsplit_once('#'), last.rsplit_once('.')) {
        (Some((_, id)), _) => format!("#{}", id.split(['.', ':', '[']).next().unwrap_or_default()),
        (None, Some((_, class))) => format!(".{}", class.split([':', '[']).next().unwrap_or_default()),
        (None, None) => last.split([':', '[']).next().unwrap_or_default().to_ascii_lowercase(),
    };
    let ids = selector.matches('#').count() as u32;
    let classes = selector.matches(['.', '[', ':']).count() as u32;
    let tags = selector.split([' ', '>', '+', '~']).filter(|s| s.starts_with(|c: char| c.is_ascii_alphabetic())).count() as u32;
    (if key.is_empty() { "*".into() } else { key }, ids.min(255) << 16 | classes.min(255) << 8 | tags.min(255))
}

fn strip_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some((before, after)) = rest.split_once("/*") {
        out.push_str(before);
        rest = after.split_once("*/").map_or("", |(_, r)| r);
    }
    out.push_str(rest);
    out.replace("<!--", " ").replace("-->", " ")
}

impl Sheet {
    /// Adds the rules of a `<style>` element. At-rules are skipped, as are selectors on our own classes.
    pub fn add(&mut self, css: &str) {
        let css = strip_comments(css);
        let (mut depth, mut skipped, mut start, mut selectors) = (0usize, false, 0, "");
        for (i, c) in css.char_indices() {
            match c {
                '{' => {
                    if depth == 0 {
                        selectors = css.get(start..i).unwrap_or_default().rsplit(';').next().unwrap_or_default().trim();
                        skipped = selectors.starts_with('@');
                        start = i + 1;
                    }
                    depth += 1;
                }
                '}' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        if !skipped {
                            self.add_rule(selectors, css.get(start..i).unwrap_or_default());
                        }
                        start = i + 1;
                    }
                }
                _ => {}
            }
        }
    }

    fn add_rule(&mut self, selectors: &str, body: &str) {
        for text in selectors.split(',').map(str::trim) {
            if self.count >= MAX_RULES || text.len() > 200 || body.len() > 4000 || text.contains(".rt-") {
                continue;
            }
            let Ok(selector) = Selector::parse(text) else { continue };
            let (key, specificity) = index_of(text);
            self.count += 1;
            self.rules.entry(key).or_default().push(Rule { selector, specificity, order: self.count, body: body.to_owned() });
        }
    }

    /// Declarations that apply to the element, weakest first.
    pub fn matching(&self, element: &ElementRef<'_>) -> Vec<&str> {
        if self.count == 0 {
            return Vec::new();
        }
        let value = element.value();
        let keys = ["*".to_owned(), value.name().to_owned()]
            .into_iter()
            .chain(value.classes().take(16).map(|c| format!(".{c}")))
            .chain(value.id().map(|id| format!("#{id}")));
        let mut found: Vec<&Rule> = Vec::new();
        for rule in keys.filter_map(|k| self.rules.get(&k)).flatten() {
            if self.matches.get() >= MAX_MATCHES {
                break;
            }
            self.matches.set(self.matches.get() + 1);
            if rule.selector.matches(element) {
                found.push(rule);
            }
        }
        found.sort_by_key(|r| (r.specificity, r.order));
        found.iter().map(|r| r.body.as_str()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_read() {
        assert_eq!(color("#f00"), Some(Color::rgb(255, 0, 0)));
        assert_eq!(color("rgb(1, 2, 3)"), Some(Color::rgb(1, 2, 3)));
        assert_eq!((color("rgba(0,0,0,0)"), color("transparent"), color("#é")), (None, None, None));
        assert_eq!(length("16px", Length::ZERO), Some(Length::pt(12.0)));
        assert_eq!(length("150%", Length::pt(10.0)), Some(Length::pt(15.0)));
        assert_eq!(mso_list("l0 level2 lfo3"), Some((3, 1)));
        assert_eq!(declarations("a: 1; b:'x;y' !important").map(|d| d.1.to_owned()).collect::<Vec<_>>(), ["1", "'x;y'"]);
    }

    #[test]
    fn the_stronger_rule_comes_last() {
        let html = scraper::Html::parse_document("<div class=a><p id=x class=b>t</p></div>");
        let mut sheet = Sheet::default();
        sheet.add("@media print { p { color: red } } /* c */ div.a > p { color: blue } p { color: green } #x { color: black }");
        let p = Selector::parse("p").ok().and_then(|s| html.select(&s).next());
        assert_eq!(p.map(|p| sheet.matching(&p)), Some(vec![" color: green ", " color: blue ", " color: black "]));
    }
}
