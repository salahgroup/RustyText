//! `numbering.xml`: one abstract definition and instance per list, plus one instance per restart.

use super::props::{paragraph_properties, run_properties, val};
use crate::names::{NUMBER_FORMATS, name};
use crate::xml::Element;
use rt_core::Length;
use rt_document::{ListDef, ListId, ListLevel, Marker, StyleId, StyleSheet};
use std::collections::{BTreeMap, HashMap};

/// Instances that restart a list: list, level and first number.
pub(super) type Restarts = BTreeMap<(ListId, u8, u32), u32>;

fn level(index: usize, level: &ListLevel, style: Option<&StyleId>) -> Element {
    let (format, text) = match &level.marker {
        Marker::None => ("none", ""),
        Marker::Bullet(b) => ("bullet", b.as_str()),
        Marker::Number { format, template } => (name(NUMBER_FORMATS, format).unwrap_or("decimal"), template.as_str()),
    };
    let mut e = Element::new("w:lvl").with("w:ilvl", index);
    e.push(val("w:start", level.start));
    e.push(val("w:numFmt", format));
    if let Some(style) = style {
        e.push(val("w:pStyle", &style.0));
    }
    if level.gap == Length(1) {
        e.push(val("w:suff", "nothing"));
    } else if level.gap > Length::ZERO {
        e.push(val("w:suff", "space"));
    }
    e.push(val("w:lvlText", text));
    e.push(val("w:lvlJc", "left"));
    e.push_used(paragraph_properties(&level.para, Default::default()));
    let size = level.char.size.unwrap_or(Length::pt(11.0));
    e.push_used(run_properties(&level.char, None, size));
    e
}

/// The paragraph style linked to each level of a list, as headings are.
fn linked(styles: &StyleSheet) -> HashMap<(ListId, usize), &StyleId> {
    styles.styles.iter().filter_map(|(id, s)| s.list.map(|l| ((l.list, usize::from(l.level)), id))).collect()
}

pub(super) fn numbering(lists: &BTreeMap<ListId, ListDef>, styles: &StyleSheet, restarts: &Restarts) -> Element {
    let mut root = Element::new("w:numbering");
    let linked = linked(styles);
    for (id, list) in lists.iter().filter(|(id, _)| id.0 != 0) {
        let mut e = Element::new("w:abstractNum").with("w:abstractNumId", id.0);
        e.push(val("w:multiLevelType", "multilevel"));
        if let Some(name) = &list.name {
            e.push(val("w:name", name));
        }
        list.levels.iter().take(9).enumerate().for_each(|(i, l)| e.push(level(i, l, linked.get(&(*id, i)).copied())));
        root.push(e);
    }
    let instance = |num: u32, list: ListId| Element::new("w:num").with("w:numId", num).child_el(val("w:abstractNumId", list.0));
    for id in lists.keys().filter(|id| id.0 != 0) {
        root.push(instance(id.0, *id));
    }
    let mut ordered: Vec<_> = restarts.iter().filter(|((list, ..), _)| lists.contains_key(list)).collect();
    ordered.sort_by_key(|(_, num)| **num);
    for ((list, level, start), num) in ordered {
        let over = Element::new("w:lvlOverride").with("w:ilvl", level).child_el(val("w:startOverride", start));
        root.push(instance(*num, *list).child_el(over));
    }
    root
}
