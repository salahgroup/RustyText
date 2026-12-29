//! List styles, the outline numbering and nested `text:list` elements.

use super::{Lists, Reader, Sink};
use crate::common::chars;
use crate::common::units::parse_length;
use crate::common::xml::Element;
use rt_core::{Error, Length, Result};
use rt_document::{
    ListDef, ListId, ListLevel, ListRef, Marker, NoteSettings, NumberFormat, ParaProps, Restart, TabAlign, TabLeader, TabStop,
};
use std::collections::{HashMap, HashSet};

const MAX_LISTS: usize = 20_000;

#[derive(Default)]
pub(super) struct Index {
    pub by_name: HashMap<String, ListId>,
    pub defs: Lists,
    /// Numbering of heading styles given by the outline style, by style name.
    pub outline: HashMap<String, ListRef>,
    /// Lists already begun: a new top element starts them again unless told to go on.
    begun: HashSet<ListId>,
    by_element: HashMap<String, ListId>,
}

/// The state of one `text:list` while walking it.
#[derive(Clone, Copy)]
pub(super) struct Current {
    list: ListId,
    restart: bool,
}

pub(super) fn number_format(text: Option<&str>) -> NumberFormat {
    match text.unwrap_or_default() {
        "1" => NumberFormat::Decimal,
        "a" => NumberFormat::LowerLetter,
        "A" => NumberFormat::UpperLetter,
        "i" => NumberFormat::LowerRoman,
        "I" => NumberFormat::UpperRoman,
        "" => NumberFormat::None,
        t if t.starts_with("01") => NumberFormat::DecimalZero,
        t if t.starts_with("1st") => NumberFormat::Ordinal,
        _ => NumberFormat::Decimal,
    }
}

fn marker(e: &Element, level: usize) -> Marker {
    match e.name.as_str() {
        "text:list-level-style-bullet" => Marker::Bullet(chars::clip(e.attr("text:bullet-char").unwrap_or("•"))),
        "text:list-level-style-image" => Marker::Bullet("•".into()),
        _ => {
            let format = number_format(e.attr("style:num-format"));
            let template = template(e, level);
            let empty = format == NumberFormat::None && e.attr("rt:number").is_none();
            if empty && !template.contains(|c| c != '%' && !char::is_ascii_digit(&c)) {
                Marker::None
            } else {
                Marker::Number { format, template: chars::clip(&template) }
            }
        }
    }
}

fn template(e: &Element, level: usize) -> String {
    if let Some(exact) = e.attr("loext:num-list-format") {
        // LibreOffice closes each reference with a second `%`.
        let mut out = exact.to_owned();
        for n in 1..=10 {
            out = out.replace(&format!("%{n}%"), &format!("%{n}"));
        }
        return out;
    }
    let shown: usize = e.attr("text:display-levels").and_then(|v| v.parse().ok()).unwrap_or(1).clamp(1, level);
    let numbers: Vec<String> = (level + 1 - shown..=level).map(|n| format!("%{n}")).collect();
    let numbers = if e.attr("style:num-format").unwrap_or_default().is_empty() { String::new() } else { numbers.join(".") };
    format!("{}{numbers}{}", e.attr("style:num-prefix").unwrap_or_default(), e.attr("style:num-suffix").unwrap_or_default())
}

fn indents(properties: &Element) -> (ParaProps, Length) {
    let len = |e: &Element, name: &str| e.attr(name).and_then(parse_length);
    let gap = len(properties, "text:min-label-distance").unwrap_or_default();
    let mut para = ParaProps::default();
    if let Some(a) = properties.child("style:list-level-label-alignment") {
        para.indent_start = len(a, "fo:margin-left");
        para.indent_first = len(a, "fo:text-indent");
        if let Some(position) = len(a, "text:list-tab-stop-position") {
            para.tabs = Some(vec![TabStop { position, align: TabAlign::Start, leader: TabLeader::None }]);
        }
    } else {
        let before = len(properties, "text:space-before");
        let width = len(properties, "text:min-label-width");
        if before.is_some() || width.is_some() {
            para.indent_start = Some(before.unwrap_or_default() + width.unwrap_or_default());
            para.indent_first = Some(-width.unwrap_or_default());
        }
    }
    (para, gap)
}

impl Reader<'_> {
    fn level(&self, e: &Element, level: usize) -> ListLevel {
        let (para, gap) = e.child("style:list-level-properties").map(indents).unwrap_or_default();
        let char = e.child("style:text-properties").map(|t| chars::read(t, &self.fonts, Length::pt(12.0))).unwrap_or_default();
        let start = e.attr("text:start-value").and_then(|v| v.parse().ok()).unwrap_or(1);
        ListLevel { marker: marker(e, level), start, char, para, gap }
    }

    fn definition(&self, style: &Element) -> ListDef {
        let mut levels: Vec<Option<ListLevel>> = vec![None; 9];
        for e in style.elements() {
            let level: usize = e.attr("text:level").and_then(|v| v.parse().ok()).unwrap_or(0);
            if let Some(slot) = level.checked_sub(1).and_then(|i| levels.get_mut(i)) {
                *slot = Some(self.level(e, level));
            }
        }
        let used = levels.iter().rposition(Option::is_some).map_or(0, |i| i + 1);
        levels.truncate(used);
        let empty = || ListLevel { marker: Marker::None, start: 1, char: Default::default(), para: Default::default(), gap: Length::ZERO };
        ListDef { name: None, levels: levels.into_iter().map(|l| l.unwrap_or_else(empty)).collect() }
    }

    fn add_list(&mut self, name: Option<&str>, def: ListDef) -> ListId {
        let wanted = name.and_then(|n| n.strip_prefix("RoL")).and_then(|n| n.parse().ok()).map(ListId);
        let id = match wanted {
            Some(id) if id.0 != 0 && !self.lists.defs.contains_key(&id) => id,
            _ => ListId(self.lists.defs.keys().next_back().map_or(1, |k| k.0.saturating_add(1))),
        };
        if self.lists.defs.len() < MAX_LISTS {
            self.lists.defs.insert(id, def);
            if let Some(name) = name {
                self.lists.by_name.insert(name.to_owned(), id);
            }
        }
        id
    }

    pub(super) fn list_styles_in(&mut self, container: &Element) {
        for style in container.elements().filter(|e| e.name == "text:list-style") {
            let Some(name) = style.attr("style:name") else { continue };
            let mut def = self.definition(style);
            let ours = name.starts_with("RoL");
            def.name = style.attr("style:display-name").or((!ours).then_some(name)).map(chars::clip);
            self.add_list(Some(name), def);
        }
    }

    pub(super) fn list_styles(&mut self, root: &Element) {
        if let Some(auto) = root.child("office:automatic-styles") {
            self.list_styles_in(auto)
        }
    }

    pub(super) fn outline(&mut self, styles: &Element) {
        let Some(outline) = styles.child("text:outline-style") else { return };
        let def = self.definition(outline);
        if def.levels.iter().all(|l| l.marker == Marker::None) {
            return;
        }
        let list = self.add_list(None, def);
        for style in styles.elements().filter(|e| e.name == "style:style" && e.attr("style:list-style-name").is_none()) {
            let level = super::styles::outline_level(style).and_then(|l| l.checked_sub(1));
            if let (Some(name), Some(level)) = (style.attr("style:name"), level.filter(|l| *l < 9)) {
                self.lists.outline.insert(name.to_owned(), ListRef { list, level, restart: None });
            }
        }
    }

    pub(super) fn notes_configuration(&mut self, e: &Element) {
        let endnote = e.attr("text:note-class") == Some("endnote");
        let settings = if endnote { &mut self.doc.settings.endnotes } else { &mut self.doc.settings.footnotes };
        let default = if endnote { NoteSettings::endnotes() } else { NoteSettings::footnotes() };
        *settings = NoteSettings {
            format: e.attr("style:num-format").map_or(default.format, |f| number_format(Some(f))),
            start: e.attr("text:start-value").and_then(|v| v.parse::<u32>().ok()).map_or(1, |v| v.saturating_add(1)),
            restart: match e.attr("text:start-numbering-at") {
                Some("page") => Restart::EachPage,
                Some("chapter") => Restart::EachSection,
                _ => Restart::Never,
            },
        };
    }

    /// Reads a `text:list`; `outer` is the list it is nested in.
    pub(super) fn list(&mut self, e: &Element, outer: Option<Current>, level: usize, sink: &mut Sink) -> Result<()> {
        if level > 40 {
            return Err(Error::TooLarge("lists nested too deeply".into()));
        }
        let current = match outer {
            Some(current) => current,
            None => self.begin_list(e),
        };
        let mut current = current;
        for item in e.elements() {
            let numbered = item.name == "text:list-item";
            let start: Option<u32> = item.attr("text:start-value").and_then(|v| v.parse().ok());
            let mut first = true;
            for child in item.elements() {
                match child.name.as_str() {
                    "text:list" => self.list(child, Some(current), level + 1, sink)?,
                    "text:p" | "text:h" => {
                        let at = level.min(8) as u8;
                        if numbered && first {
                            let again = current.restart.then(|| self.level_start(current.list, at));
                            let reference = ListRef { list: current.list, level: at, restart: start.or(again) };
                            current.restart = false;
                            self.paragraph_into(child, Some(Ok(reference)), sink)?;
                        } else {
                            // A second paragraph of an item, or a list header: indented, not numbered.
                            let indent = self.lists.defs.get(&current.list).and_then(|d| d.levels.get(usize::from(at)));
                            let indent = indent.and_then(|l| l.para.indent_start);
                            self.paragraph_into(child, Some(Err(indent)), sink)?;
                        }
                        first = false;
                    }
                    _ => self.block(child, sink)?,
                }
            }
        }
        Ok(())
    }

    fn level_start(&self, list: ListId, level: u8) -> u32 {
        self.lists.defs.get(&list).and_then(|d| d.levels.get(usize::from(level))).map_or(1, |l| l.start)
    }

    fn begin_list(&mut self, e: &Element) -> Current {
        let continued = e.attr("text:continue-list").and_then(|id| self.lists.by_element.get(id)).copied();
        let list = match (continued, e.attr("text:style-name")) {
            (Some(list), _) => list,
            (None, Some(name)) => self.list_id(name),
            (None, None) => ListId(0),
        };
        if let Some(id) = e.attr("xml:id") {
            self.lists.by_element.insert(id.to_owned(), list);
        }
        let again = !self.lists.begun.insert(list);
        let goes_on = continued.is_some() || e.attr("text:continue-numbering") == Some("true");
        Current { list, restart: again && !goes_on }
    }

    pub(super) fn numbered_paragraph(&mut self, e: &Element, sink: &mut Sink) -> Result<()> {
        let list = e.attr("text:style-name").map_or(ListId(0), |n| self.list_id(n));
        let level = e.attr("text:level").and_then(|v| v.parse::<u8>().ok()).unwrap_or(1).clamp(1, 9) - 1;
        let restart = e.attr("text:start-value").and_then(|v| v.parse().ok());
        for child in e.elements().filter(|c| c.name == "text:p" || c.name == "text:h") {
            self.paragraph_into(child, Some(Ok(ListRef { list, level, restart })), sink)?;
        }
        Ok(())
    }
}
