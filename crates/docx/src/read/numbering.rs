//! `numbering.xml`: abstract definitions, instances and their overrides.

use super::props::{char_props, para_props};
use super::styles::Styles;
use crate::drawingml::Theme;
use crate::names::{NUMBER_FORMATS, variant};
use crate::values::int;
use crate::xml::Element;
use rt_core::Length;
use rt_document::{ListDef, ListId, ListLevel, ListRef, Marker, NumberFormat, StyleId};
use std::collections::{BTreeMap, HashMap, HashSet};

const MAX_LISTS: usize = 5000;

#[derive(Default)]
pub(super) struct Numbering {
    pub lists: BTreeMap<ListId, ListDef>,
    /// `w:numId` to the list that carries its counter.
    ids: HashMap<i64, ListId>,
    /// Restarts still to be put on the first paragraph that uses the instance.
    restarts: HashMap<(i64, u8), u32>,
    /// Instance and level to the paragraph style linked to them.
    linked: HashMap<(ListId, String), u8>,
}

fn level(e: &Element, theme: &Theme) -> ListLevel {
    let format = e.child_val("w:numFmt").unwrap_or("decimal");
    let text = e.child_val("w:lvlText").unwrap_or_default().to_owned();
    let marker = match format {
        "bullet" => Marker::Bullet(text),
        "none" if text.is_empty() => Marker::None,
        _ => Marker::Number { format: variant(NUMBER_FORMATS, format).unwrap_or(NumberFormat::Decimal), template: text },
    };
    // Zero means a tab follows the number; the smallest length means nothing does.
    let gap = match e.child_val("w:suff") {
        Some("space") => Length::pt(3.0),
        Some("nothing") => Length(1),
        _ => Length::ZERO,
    };
    ListLevel {
        marker,
        start: e.child_val("w:start").and_then(int).map_or(0, |v| v.clamp(0, 100_000) as u32),
        char: e.child("w:rPr").map(|r| char_props(r, theme).0).unwrap_or_default(),
        para: e.child("w:pPr").map(|p| para_props(p, theme)).unwrap_or_default(),
        gap,
    }
}

fn empty_level() -> ListLevel {
    ListLevel { marker: Marker::None, start: 1, char: Default::default(), para: Default::default(), gap: Length::ZERO }
}

fn index_of(e: &Element) -> Option<usize> {
    e.attr("w:ilvl").and_then(int).filter(|v| (0..9).contains(v)).map(|v| v as usize)
}

/// Levels of an abstract definition, following `numStyleLink` to the definition that owns them.
fn resolve<'a>(id: i64, abstracts: &HashMap<i64, &'a Element>, nums: &HashMap<i64, i64>, styles: &Styles) -> Option<&'a Element> {
    let e = *abstracts.get(&id)?;
    let Some(link) = e.child_val("w:numStyleLink") else { return Some(e) };
    let target = styles.id(link);
    let linked = styles.numbered.iter().find(|n| n.0 == target).and_then(|n| n.1);
    let by_style = linked.and_then(|num| nums.get(&num)).and_then(|a| abstracts.get(a)).copied();
    by_style.or_else(|| abstracts.values().find(|a| a.child_val("w:styleLink") == Some(link)).copied()).or(Some(e))
}

impl Numbering {
    pub fn read(root: &Element, styles: &Styles, theme: &Theme) -> Self {
        let mut out = Self::default();
        let abstracts: HashMap<i64, &Element> = root
            .elements()
            .filter(|e| e.name == "w:abstractNum")
            .filter_map(|e| Some((e.attr("w:abstractNumId").and_then(int)?, e)))
            .take(MAX_LISTS)
            .collect();
        let instances: Vec<(i64, i64, &Element)> = root
            .elements()
            .filter(|e| e.name == "w:num")
            .filter_map(|e| Some((e.attr("w:numId").and_then(int)?, e.child_val("w:abstractNumId").and_then(int)?, e)))
            .take(MAX_LISTS)
            .collect();
        let nums: HashMap<i64, i64> = instances.iter().map(|(n, a, _)| (*n, *a)).collect();
        let mut shared: HashMap<i64, ListId> = HashMap::new();
        for (num, abstract_id, e) in instances {
            let Some(source) = resolve(abstract_id, &abstracts, &nums, styles) else { continue };
            let Some(list) = u32::try_from(num).ok().filter(|n| *n > 0).map(ListId) else { continue };
            let overrides: Vec<&Element> = e.elements().filter(|o| o.name == "w:lvlOverride").collect();
            let own = overrides.iter().any(|o| o.child("w:lvl").is_some());
            let id = if own { list } else { *shared.entry(abstract_id).or_insert(list) };
            out.ids.insert(num, id);
            for o in &overrides {
                let start = o.child_val("w:startOverride").and_then(int).map(|v| v.clamp(0, 100_000) as u32);
                if let (Some(i), Some(start)) = (index_of(o), start) {
                    out.restarts.insert((num, i as u8), start);
                }
            }
            if id == list {
                out.define(list, source, &overrides, theme);
            }
        }
        out
    }

    fn define(&mut self, id: ListId, source: &Element, overrides: &[&Element], theme: &Theme) {
        let mut levels = vec![empty_level(); 9];
        let own = overrides.iter().filter_map(|o| o.child("w:lvl"));
        for e in source.elements().filter(|e| e.name == "w:lvl").take(32).chain(own.take(32)) {
            let Some(i) = index_of(e) else { continue };
            levels[i] = level(e, theme);
            if let Some(style) = e.child_val("w:pStyle") {
                self.linked.insert((id, style.to_owned()), i as u8);
            }
        }
        let name = source.child_val("w:name").map(str::to_owned);
        self.lists.insert(id, ListDef { name, levels });
    }

    /// The list of a `w:numPr`. `style_list` serves when only the level is given.
    pub fn reference(&mut self, num: Option<i64>, level: Option<i64>, style_list: Option<ListRef>) -> Option<ListRef> {
        let level = level.map_or_else(|| style_list.map_or(0, |l| l.level), |v| v.clamp(0, 8) as u8);
        let Some(num) = num else { return style_list.map(|l| ListRef { level, ..l }) };
        if num == 0 {
            return Some(ListRef { list: ListId(0), level: 0, restart: None });
        }
        let list = *self.ids.get(&num)?;
        Some(ListRef { list, level, restart: self.restarts.remove(&(num, level)) })
    }

    /// Lists of the paragraph styles: the level may come from the list definition.
    pub fn style_lists(&self, styles: &Styles) -> Vec<(StyleId, ListRef)> {
        let mut seen = HashSet::new();
        let entry = |(id, num, level, file_id): &(StyleId, Option<i64>, Option<i64>, String)| {
            let list = match (*num)? {
                0 => ListId(0),
                n => *self.ids.get(&n)?,
            };
            let linked = self.linked.get(&(list, file_id.clone())).copied();
            let level = level.map_or_else(|| linked.unwrap_or(0), |v| v.clamp(0, 8) as u8);
            Some((id.clone(), ListRef { list, level, restart: None }))
        };
        styles.numbered.iter().filter_map(entry).filter(|(id, _)| seen.insert(id.clone())).collect()
    }
}
