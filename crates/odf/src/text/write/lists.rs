//! List styles, and paragraphs of lists nested into `text:list` elements.

use super::Writer;
use crate::common::chars;
use crate::common::units::length;
use crate::common::xml::Element;
use rt_core::Length;
use rt_document::{ListDef, ListId, ListLevel, Marker, NumberFormat};

pub(super) fn list_name(id: ListId) -> String {
    format!("RoL{}", id.0)
}

pub(super) fn num_format(format: NumberFormat) -> &'static str {
    match format {
        NumberFormat::Decimal => "1",
        NumberFormat::DecimalZero => "01, 02, 03, ...",
        NumberFormat::UpperRoman => "I",
        NumberFormat::LowerRoman => "i",
        NumberFormat::UpperLetter => "A",
        NumberFormat::LowerLetter => "a",
        NumberFormat::Ordinal => "1st, 2nd, 3rd, ...",
        NumberFormat::None => "",
    }
}

/// Positions of the `%n` references of a template.
fn references(template: &str) -> Vec<usize> {
    template.match_indices('%').filter(|(i, _)| template[i + 1..].starts_with(|c: char| c.is_ascii_digit())).map(|m| m.0).collect()
}

fn marker(level: &ListLevel, number: usize) -> Element {
    let (name, mut e) = match &level.marker {
        Marker::Bullet(sign) => ("text:list-level-style-bullet", Element::default().with("text:bullet-char", sign.clone())),
        Marker::None => ("text:list-level-style-number", Element::default().with("style:num-format", "")),
        Marker::Number { format, template } => {
            let mut e = Element::default().with("style:num-format", num_format(*format));
            if *format == NumberFormat::None {
                e.set("rt:number", "true")
            }
            let found = references(template);
            let prefix = found.first().map_or(template.as_str(), |i| &template[..*i]);
            let suffix = found.last().map_or("", |i| &template[i + 2..]);
            e.set("style:num-prefix", prefix);
            e.set("style:num-suffix", suffix);
            e.set("text:display-levels", found.len().max(1).to_string());
            let mut closed = template.clone();
            for n in 1..=9 {
                closed = closed.replace(&format!("%{n}"), &format!("%{n}%"));
            }
            e.set("loext:num-list-format", closed);
            ("text:list-level-style-number", e)
        }
    };
    e.name = name.into();
    e.set("text:level", number.to_string());
    if level.start != 1 {
        e.set("text:start-value", level.start.to_string())
    }
    e
}

impl Writer<'_> {
    pub(super) fn list_style(&self, id: ListId, list: &ListDef) -> Element {
        let mut style = Element::new("text:list-style").with("style:name", list_name(id)).opt("style:display-name", list.name.clone());
        for (i, level) in list.levels.iter().enumerate() {
            let mut e = marker(level, i + 1);
            let mut label = Element::new("style:list-level-label-alignment").with("text:label-followed-by", "listtab");
            let para = &level.para;
            if let Some(v) = para.indent_start {
                label.set("fo:margin-left", length(v))
            }
            if let Some(v) = para.indent_first {
                label.set("fo:text-indent", length(v))
            }
            if let Some(tab) = para.tabs.as_ref().and_then(|t| t.first()) {
                label.set("text:list-tab-stop-position", length(tab.position))
            }
            let mut properties =
                Element::new("style:list-level-properties").with("text:list-level-position-and-space-mode", "label-alignment");
            if level.gap != Length::ZERO {
                properties.set("text:min-label-distance", length(level.gap))
            }
            properties.push(label);
            e.push(properties);
            let text = chars::write(&level.char);
            if !text.is_bare() {
                e.push(text)
            }
            style.push(e);
        }
        style
    }
}

/// One paragraph of a list, ready to be nested.
pub(super) struct Item {
    pub level: u8,
    pub restart: Option<u32>,
    pub paragraph: Element,
    /// Paragraphs of the same item, not numbered.
    pub more: Vec<Element>,
}

fn nest(items: &mut std::iter::Peekable<std::vec::IntoIter<Item>>, depth: u8) -> Element {
    let mut list = Element::new("text:list");
    while items.peek().is_some_and(|i| i.level >= depth) {
        let mut entry = Element::new("text:list-item");
        if let Some(item) = items.next_if(|i| i.level == depth) {
            if let Some(start) = item.restart {
                entry.set("text:start-value", start.to_string())
            }
            entry.push(item.paragraph);
            item.more.into_iter().for_each(|p| entry.push(p));
        }
        if items.peek().is_some_and(|i| i.level > depth) {
            entry.push(nest(items, depth + 1))
        }
        list.push(entry);
    }
    list
}

/// The `text:list` holding consecutive paragraphs of one list.
pub(super) fn tree(id: ListId, items: Vec<Item>) -> Element {
    let restarts = items.first().is_some_and(|i| i.restart.is_some());
    let mut list = nest(&mut items.into_iter().peekable(), 0);
    list.set("text:style-name", list_name(id));
    if !restarts {
        list.set("text:continue-numbering", "true")
    }
    list
}
