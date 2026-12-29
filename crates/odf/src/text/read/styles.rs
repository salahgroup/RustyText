//! Named styles, default styles and the resolution of automatic styles.

use super::Reader;
use crate::common::chars::{self, clip};
use crate::common::inset::{self, To};
use crate::common::units::{parse_length, parse_percent};
use crate::common::xml::Element;
use crate::common::{borders, paras};
use crate::text::names;
use rt_core::{Language, Length};
use rt_document::{CharProps, ListRef, ParaProps, Style, StyleId, StyleKind, TabAlign, TabLeader, TabStop};
use std::collections::HashMap;

/// Deepest chain of parent styles followed.
const MAX_CHAIN: usize = 32;

#[derive(Default)]
pub(super) struct Index {
    ids: HashMap<(StyleKind2, String), StyleId>,
    /// Tab positions written on each style, which replace those of its parents.
    tabs: HashMap<StyleId, Vec<Length>>,
    sizes: HashMap<StyleId, Length>,
    /// Automatic paragraph styles already read, of the part being read.
    pub paragraphs: HashMap<String, ParaRef>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum StyleKind2 {
    Paragraph,
    Character,
    Table,
}

fn key(kind: StyleKind) -> StyleKind2 {
    match kind {
        StyleKind::Paragraph => StyleKind2::Paragraph,
        StyleKind::Character => StyleKind2::Character,
        StyleKind::Table => StyleKind2::Table,
    }
}

fn kind(e: &Element) -> Option<StyleKind> {
    match e.attr("style:family")? {
        "paragraph" => Some(StyleKind::Paragraph),
        "text" => Some(StyleKind::Character),
        "table" => Some(StyleKind::Table),
        _ => None,
    }
}

/// What the style named by a paragraph says.
#[derive(Default, Clone)]
pub(super) struct ParaRef {
    pub style: Option<StyleId>,
    pub props: ParaProps,
    pub char: CharProps,
    /// Empty when the style removes the list.
    pub list_style: Option<String>,
    pub master: Option<(String, Option<u32>)>,
    pub column_before: bool,
    pub page_after: bool,
    pub column_after: bool,
}

pub(super) fn master(style: &Element, properties: Option<&Element>) -> Option<(String, Option<u32>)> {
    let name = style.attr("style:master-page-name").filter(|n| !n.is_empty())?;
    let number = properties.and_then(|p| p.attr("style:page-number")).and_then(|n| n.parse().ok());
    Some((name.to_owned(), number))
}

impl Reader<'_> {
    pub(super) fn common_styles(&mut self, root: &Element) {
        let Some(styles) = root.child("office:styles") else { return self.ensure_normal() };
        // Identifiers first, so that parents may come after their children.
        let mut named = Vec::new();
        let mut taken = std::collections::HashSet::new();
        for e in styles.elements().filter(|e| e.name == "style:style") {
            let (Some(kind), Some(name)) = (kind(e), e.attr("style:name")) else { continue };
            let id = match e.attr("rt:id") {
                Some(id) if !taken.contains(id) => id.to_owned(),
                _ => names::identifier(name, kind, |id| taken.contains(id)),
            };
            taken.insert(id.clone());
            self.styles.ids.insert((key(kind), name.to_owned()), StyleId(id.clone()));
            named.push((StyleId(id), kind, name, e));
        }
        for e in styles.elements() {
            match e.name.as_str() {
                "style:default-style" if e.attr("style:family") == Some("paragraph") => self.default_style(e),
                "style:default-style" if e.attr("style:family") == Some("table") => {
                    let model = e.child("style:table-properties").and_then(|p| p.attr("table:border-model"));
                    self.collapsing = model == Some("collapsing");
                }
                "text:notes-configuration" => self.notes_configuration(e),
                "number:date-style" | "number:time-style" => {
                    if let Some(name) = e.attr("style:name") {
                        let language = self.sheet.default_char.language.as_ref().map_or("", |l| l.0.as_str());
                        let picture = crate::common::dates::picture(e, language);
                        self.pages.date_styles.insert(name.to_owned(), picture);
                    }
                }
                _ => {}
            }
        }
        self.list_styles_in(styles);
        self.outline(styles);
        let written = self.written_sizes(&named);
        let default = self.sheet.default_char.size.unwrap_or(Length::pt(12.0));
        for (id, kind, name, e) in named {
            let parent = written.get(&id).and_then(|w| w.0.as_ref());
            let around = parent.map_or(default, |p| size_in(&written, p, default, 0));
            let style = self.style(e, kind, name, &id, around);
            self.sheet.styles.insert(id, style);
        }
        self.ensure_normal();
        self.cleared_tabs();
        inset::convert_styles(&mut self.sheet);
    }

    fn ensure_normal(&mut self) {
        // What LibreOffice uses when the file names no font it declares.
        self.sheet.default_char.font.get_or_insert_with(|| "Liberation Serif".into());
        self.sheet.default_char.size.get_or_insert(Length::pt(12.0));
        let normal = Style { built_in: true, ..Style::new("Normal", StyleKind::Paragraph) };
        self.sheet.styles.entry(StyleId::normal()).or_insert(normal);
    }

    fn default_style(&mut self, e: &Element) {
        let text = e.child("style:text-properties");
        if let Some(t) = text {
            self.sheet.default_char = chars::read(t, &self.fonts, Length::pt(12.0));
        }
        if let Some(p) = e.child("style:paragraph-properties") {
            self.sheet.default_para = paras::read(p, text);
            if let Some(tab) = p.attr("style:tab-stop-distance").and_then(parse_length).filter(|l| l.0 > 0) {
                self.doc.settings.default_tab = tab
            }
        }
        let language = self.sheet.default_char.language.clone();
        self.doc.settings.language = e.attr("rt:language").map(|l| Language(clip(l))).or(language).unwrap_or_default();
        let hyphenate = self.sheet.default_para.hyphenate == Some(true);
        self.doc.settings.hyphenate = e.attr("rt:hyphenate").map_or(hyphenate, |v| v == "true");
    }

    fn written_sizes<'e>(&self, named: &[(StyleId, StyleKind, &str, &'e Element)]) -> Sizes<'e> {
        let entry = |(id, kind, _, e): &(StyleId, StyleKind, &str, &'e Element)| {
            let parent = e.attr("style:parent-style-name").and_then(|p| self.styles.ids.get(&(key(*kind), p.to_owned())));
            let size = e.child("style:text-properties").and_then(|t| t.attr("fo:font-size"));
            (id.clone(), (parent.cloned(), size))
        };
        named.iter().map(entry).collect()
    }

    /// `around` is the size of the parent style, which a share of it refers to.
    fn style(&mut self, e: &Element, kind: StyleKind, name: &str, id: &StyleId, around: Length) -> Style {
        let parent_kind = |attr: &str| e.attr(attr).and_then(|p| self.styles.ids.get(&(key(kind), p.to_owned()))).cloned();
        let display = e.attr("style:display-name").map_or_else(|| names::decode(name), str::to_owned);
        let mut style = Style {
            based_on: parent_kind("style:parent-style-name").filter(|p| p != id),
            next: parent_kind("style:next-style-name").filter(|n| n != id),
            built_in: names::is_built_in(&id.0),
            hidden: e.attr("style:hidden") == Some("true") || e.attr("loext:hidden") == Some("true"),
            ..Style::new(&clip(&display), kind)
        };
        let text = e.child("style:text-properties");
        if let Some(t) = text {
            style.char = chars::read(t, &self.fonts, around);
        }
        if let Some(size) = style.char.size {
            self.styles.sizes.insert(id.clone(), size);
        }
        if kind == StyleKind::Paragraph {
            let empty = Element::default();
            let properties = e.child("style:paragraph-properties");
            style.para = paras::read(properties.unwrap_or(&empty), text);
            style.para.outline_level = outline_level(e);
            if let Some(tabs) = properties.and_then(|p| p.child("style:tab-stops")) {
                self.styles.tabs.insert(id.clone(), tab_positions(tabs));
            }
            if let Some(list) = e.attr("style:list-style-name") {
                let level = e.attr("rt:list-level").and_then(|l| l.parse().ok()).unwrap_or(0).min(8);
                let restart = e.attr("rt:list-restart").and_then(|l| l.parse().ok());
                style.list = Some(ListRef { list: self.list_id(list), level, restart });
            } else {
                style.list = self.lists.outline.get(name).copied();
            }
        }
        if kind == StyleKind::Table {
            style.table = e.child("style:table-properties").map(super::table::properties);
            if let (Some(t), Some(p)) = (style.table.as_mut(), e.child("style:table-properties")) {
                t.shading = borders::read_shading(p).unwrap_or_default();
            }
        }
        style
    }

    /// Tab positions in force in a style: those of the nearest style that writes a list.
    fn tab_positions<'a>(&'a self, mut id: Option<&'a StyleId>) -> Vec<Length> {
        for _ in 0..MAX_CHAIN {
            let Some(current) = id else { break };
            if let Some(tabs) = self.styles.tabs.get(current) {
                return tabs.clone();
            }
            id = self.sheet.styles.get(current).and_then(|s| s.based_on.as_ref());
        }
        Vec::new()
    }

    /// A list of tabs replaces the inherited one; the model wants each removed stop said.
    fn add_clears(&self, tabs: &mut Vec<TabStop>, element: &Element, parent: Option<&StyleId>) {
        let listed = tab_positions(element);
        for position in self.tab_positions(parent) {
            if !listed.contains(&position) && !tabs.iter().any(|t| t.position == position) {
                tabs.push(TabStop { position, align: TabAlign::Clear, leader: TabLeader::None })
            }
        }
    }

    fn cleared_tabs(&mut self) {
        let mut updates = Vec::new();
        for (id, listed) in &self.styles.tabs {
            let Some(style) = self.sheet.styles.get(id) else { continue };
            let Some(mut tabs) = style.para.tabs.clone() else { continue };
            for position in self.tab_positions(style.based_on.as_ref()) {
                if !listed.contains(&position) && !tabs.iter().any(|t| t.position == position) {
                    tabs.push(TabStop { position, align: TabAlign::Clear, leader: TabLeader::None })
                }
            }
            updates.push((id.clone(), tabs));
        }
        for (id, tabs) in updates {
            if let Some(style) = self.sheet.styles.get_mut(&id) {
                style.para.tabs = Some(tabs)
            }
        }
    }

    pub(super) fn style_id(&self, kind: StyleKind, name: &str) -> Option<StyleId> {
        self.styles.ids.get(&(key(kind), name.to_owned())).cloned()
    }

    /// Font size of a paragraph style, for relative sizes.
    pub(super) fn size_of<'a>(&'a self, mut id: Option<&'a StyleId>) -> Length {
        for _ in 0..MAX_CHAIN {
            let Some(current) = id else { break };
            if let Some(size) = self.styles.sizes.get(current) {
                return *size;
            }
            id = self.sheet.styles.get(current).and_then(|s| s.based_on.as_ref());
        }
        self.sheet.default_char.size.unwrap_or(Length::pt(12.0))
    }

    /// Many paragraphs share a style: each is read once.
    pub(super) fn para_ref(&mut self, name: Option<&str>) -> ParaRef {
        let Some(name) = name else { return ParaRef::default() };
        if let Some(known) = self.styles.paragraphs.get(name) {
            return known.clone();
        }
        let resolved = self.resolve_para(name);
        self.styles.paragraphs.insert(name.to_owned(), resolved.clone());
        resolved
    }

    fn resolve_para(&self, name: &str) -> ParaRef {
        let Some(e) = self.auto.get(&("paragraph".into(), name.into())) else {
            return ParaRef { style: self.style_id(StyleKind::Paragraph, name), ..ParaRef::default() };
        };
        let style = e.attr("style:parent-style-name").and_then(|p| self.style_id(StyleKind::Paragraph, p));
        let parent = style.clone().unwrap_or_else(StyleId::normal);
        let text = e.child("style:text-properties");
        let properties = e.child("style:paragraph-properties");
        let empty = Element::default();
        let mut props = paras::read(properties.unwrap_or(&empty), text);
        if let (Some(tabs), Some(element)) = (props.tabs.as_mut(), properties.and_then(|p| p.child("style:tab-stops"))) {
            self.add_clears(tabs, element, Some(&parent));
        }
        inset::convert(&mut props, &inset::inherited(&self.sheet, Some(&parent)), To::Model);
        let size = self.size_of(Some(&parent));
        let attr = |name: &str| properties.and_then(|p| p.attr(name));
        ParaRef {
            char: text.map(|t| chars::read(t, &self.fonts, size)).unwrap_or_default(),
            list_style: e.attr("style:list-style-name").map(str::to_owned),
            master: master(e, properties),
            column_before: attr("fo:break-before") == Some("column"),
            page_after: attr("fo:break-after") == Some("page"),
            column_after: attr("fo:break-after") == Some("column"),
            style,
            props,
        }
    }

    /// Character style and direct formatting named by a span, `size` being the size around it.
    pub(super) fn text_ref(&self, name: &str, size: Length) -> (Option<StyleId>, CharProps) {
        match self.auto.get(&("text".into(), name.into())) {
            Some(e) => {
                let parent = e.attr("style:parent-style-name").and_then(|p| self.style_id(StyleKind::Character, p));
                let text = e.child("style:text-properties");
                (parent, text.map(|t| chars::read(t, &self.fonts, size)).unwrap_or_default())
            }
            None => (self.style_id(StyleKind::Character, name), CharProps::default()),
        }
    }
}

/// Parent and written font size of each named style.
type Sizes<'e> = std::collections::HashMap<StyleId, (Option<StyleId>, Option<&'e str>)>;

/// Font size of a style, following its parents for a share or for nothing.
fn size_in(styles: &Sizes<'_>, id: &StyleId, default: Length, depth: usize) -> Length {
    let Some((parent, written)) = styles.get(id).filter(|_| depth < MAX_CHAIN) else { return default };
    if let Some(size) = written.and_then(parse_length) {
        return size;
    }
    let around = parent.as_ref().map_or(default, |p| size_in(styles, p, default, depth + 1));
    written.and_then(parse_percent).map_or(around, |share| around.scale(share))
}

pub(super) fn outline_level(e: &Element) -> Option<u8> {
    let v = e.attr("style:default-outline-level")?;
    Some(v.parse::<u8>().unwrap_or(0).min(9))
}

fn tab_positions(tabs: &Element) -> Vec<Length> {
    tabs.elements().filter_map(|t| parse_length(t.attr("style:position")?)).take(100).collect()
}
