//! `styles.xml`.

use super::props::{ParagraphExtras, paragraph_properties, run_properties, val};
use super::table::table_style_properties;
use crate::names::BUILT_IN_STYLES;
use crate::xml::Element;
use rt_core::Length;
use rt_document::{ListRef, Style, StyleId, StyleKind, StyleSheet};

pub(super) fn numbering_properties(list: &ListRef, id: u32) -> Element {
    Element::new("w:numPr").child_el(val("w:ilvl", list.level)).child_el(val("w:numId", id))
}

fn size_of(sheet: &StyleSheet, id: &StyleId) -> Length {
    sheet.chain(id).iter().find_map(|s| s.char.size).or(sheet.default_char.size).unwrap_or(Length::pt(11.0))
}

/// Built-in styles go back under the name Word knows them by.
fn file_name<'a>(id: &str, style: &'a Style) -> &'a str {
    BUILT_IN_STYLES.iter().find(|(_, i, n)| *i == id && *n == style.name).map_or(&style.name, |b| b.0)
}

fn style_element(sheet: &StyleSheet, id: &StyleId, style: &Style) -> Element {
    let kind = match style.kind {
        StyleKind::Paragraph => "paragraph",
        StyleKind::Character => "character",
        StyleKind::Table => "table",
    };
    let mut e = Element::new("w:style").with("w:type", kind).with("w:styleId", &id.0);
    if *id == StyleId::normal() && style.kind == StyleKind::Paragraph {
        e = e.with("w:default", 1);
    }
    if !style.built_in {
        e = e.with("w:customStyle", 1);
    }
    e.push(val("w:name", file_name(&id.0, style)));
    let known = |id: &&StyleId| sheet.styles.contains_key(*id);
    if let Some(parent) = style.based_on.as_ref().filter(known) {
        e.push(val("w:basedOn", &parent.0));
    }
    if let Some(next) = style.next.as_ref().filter(known) {
        e.push(val("w:next", &next.0));
    }
    if style.hidden {
        e.push(Element::new("w:semiHidden"));
    }
    e.push(Element::new("w:qFormat"));
    if style.kind != StyleKind::Character {
        let numbering = style.list.as_ref().map(|l| numbering_properties(l, l.list.0));
        e.push_used(paragraph_properties(&style.para, ParagraphExtras { numbering, ..Default::default() }));
    }
    e.push_used(run_properties(&style.char, None, size_of(sheet, id)));
    if let Some(table) = style.table.as_ref().filter(|_| style.kind == StyleKind::Table) {
        e.push_used(table_style_properties(table));
    }
    e
}

pub(super) fn styles(sheet: &StyleSheet) -> Element {
    let size = sheet.default_char.size.unwrap_or(Length::pt(11.0));
    let defaults = Element::new("w:docDefaults")
        .child_el(Element::new("w:rPrDefault").child_el(run_properties(&sheet.default_char, None, size)))
        .child_el(Element::new("w:pPrDefault").child_el(paragraph_properties(&sheet.default_para, Default::default())));
    let mut root = Element::new("w:styles").child_el(defaults);
    sheet.styles.iter().for_each(|(id, style)| root.push(style_element(sheet, id, style)));
    root
}
