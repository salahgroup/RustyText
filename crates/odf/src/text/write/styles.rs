//! `office:styles`: default and named styles, lists, and numbering of notes.

use super::Writer;
use super::lists::{list_name, num_format};
use crate::common::inset::{self, To};
use crate::common::units::length;
use crate::common::xml::Element;
use crate::common::{borders, chars, paras};
use crate::text::names;
use rt_document::{NoteSettings, Restart, Style, StyleId, StyleKind, TabAlign, TabStop};

impl Writer<'_> {
    /// Tab stops in force in a style, its parents included.
    pub(super) fn tabs_of(&self, id: &StyleId) -> Vec<TabStop> {
        let mut tabs = self.doc.styles.default_para.tabs.clone().unwrap_or_default();
        for style in self.doc.styles.chain(id).iter().rev() {
            for tab in style.para.tabs.iter().flatten() {
                tabs.retain(|t| t.position != tab.position);
                if tab.align != TabAlign::Clear {
                    tabs.push(*tab)
                }
            }
        }
        tabs
    }

    /// Name in the file of a style of the document, if it has it.
    pub(super) fn style_name(&self, id: &StyleId, kind: StyleKind) -> Option<String> {
        let style = self.doc.styles.styles.get(id).filter(|s| s.kind == kind)?;
        Some(names::odf_name(&id.0, style.kind))
    }

    fn default_style(&self) -> Element {
        let sheet = &self.doc.styles;
        let settings = &self.doc.settings;
        let mut paragraph = paras::write(&sheet.default_para, &[]);
        paragraph.set("style:tab-stop-distance", length(settings.default_tab));
        let mut text = chars::write(&sheet.default_char);
        if let Some(h) = sheet.default_para.hyphenate {
            text.set("fo:hyphenate", h.to_string())
        }
        let mut e = Element::new("style:default-style")
            .with("style:family", "paragraph")
            .with("rt:language", settings.language.0.clone())
            .with("rt:hyphenate", settings.hyphenate.to_string());
        e.push(paragraph);
        e.push(text);
        e
    }

    fn named_style(&self, id: &StyleId, style: &Style) -> Element {
        let name = names::odf_name(&id.0, style.kind);
        let family = match style.kind {
            StyleKind::Paragraph => "paragraph",
            StyleKind::Character => "text",
            StyleKind::Table => "table",
        };
        let mut e = Element::new("style:style").with("style:name", name.clone()).with("style:family", family);
        if names::decode(&name) != style.name {
            e.set("style:display-name", style.name.clone())
        }
        if names::identifier(&name, style.kind, |_| false) != id.0 {
            e.set("rt:id", id.0.clone())
        }
        for (attr, other) in [("style:parent-style-name", &style.based_on), ("style:next-style-name", &style.next)] {
            if let Some(other) = other.as_ref().and_then(|o| self.style_name(o, style.kind)) {
                e.set(attr, other)
            }
        }
        if style.hidden {
            e.set("style:hidden", "true")
        }
        // An empty name takes away the list of the parent.
        if style.list.is_some_and(|l| !self.doc.lists.contains_key(&l.list)) {
            e.set("style:list-style-name", "")
        }
        if let Some(list) = style.list.filter(|l| self.doc.lists.contains_key(&l.list)) {
            e.set("style:list-style-name", list_name(list.list));
            if list.level > 0 {
                e.set("rt:list-level", list.level.to_string())
            }
            if let Some(restart) = list.restart {
                e.set("rt:list-restart", restart.to_string())
            }
        }
        if style.kind == StyleKind::Paragraph {
            if let Some(level) = style.para.outline_level {
                e.set("style:default-outline-level", if level == 0 { String::new() } else { level.to_string() })
            }
            let inherited = style.based_on.as_ref().map(|p| self.tabs_of(p));
            let inherited = inherited.unwrap_or_else(|| self.doc.styles.default_para.tabs.clone().unwrap_or_default());
            let mut para = style.para.clone();
            inset::convert(&mut para, &inset::inherited(&self.doc.styles, style.based_on.as_ref()), To::File);
            let paragraph = paras::write(&para, &inherited);
            if !paragraph.is_bare() {
                e.push(paragraph)
            }
        }
        if let Some(table) = &style.table {
            let mut properties = super::table::properties(table, rt_core::Length::ZERO);
            borders::write_shading(&mut properties, table.shading);
            e.push(properties)
        }
        let mut text = chars::write(&style.char);
        if let Some(h) = style.para.hyphenate {
            text.set("fo:hyphenate", h.to_string())
        }
        if !text.is_bare() {
            e.push(text)
        }
        e
    }

    pub(super) fn common_styles(&self) -> Element {
        let mut styles = Element::new("office:styles");
        styles.push(self.default_style());
        // The arrow head of arrow shapes.
        styles.push(
            Element::new("draw:marker").with("draw:name", "Arrow").with("svg:viewBox", "0 0 20 30").with("svg:d", "M10 0l-10 30h20z"),
        );
        // Parents of frames and pictures: without them LibreOffice draws its own border.
        for name in ["Frame", "Graphics"] {
            styles.push(Element::new("style:style").with("style:name", name).with("style:family", "graphic"))
        }
        for (id, style) in &self.doc.styles.styles {
            styles.push(self.named_style(id, style))
        }
        for (id, list) in self.doc.lists.iter() {
            styles.push(self.list_style(*id, list))
        }
        styles.push(notes_configuration("footnote", &self.doc.settings.footnotes));
        styles.push(notes_configuration("endnote", &self.doc.settings.endnotes));
        if let Some(n) = self.doc.sections.iter().find_map(|s| s.page.line_numbering) {
            let restart = match n.restart {
                Restart::EachSection => Some("section"),
                _ => None,
            };
            styles.push(
                Element::new("text:linenumbering-configuration")
                    .with("text:number-lines", "true")
                    .with("text:increment", n.every.to_string())
                    .with("text:offset", length(n.distance))
                    .with("text:restart-on-page", (n.restart == Restart::EachPage).to_string())
                    .with("style:num-format", "1")
                    .with("rt:start", n.start.to_string())
                    .opt("rt:restart", restart),
            )
        }
        styles
    }
}

fn notes_configuration(class: &str, settings: &NoteSettings) -> Element {
    let restart = match settings.restart {
        Restart::Never => "document",
        Restart::EachPage => "page",
        Restart::EachSection => "chapter",
    };
    Element::new("text:notes-configuration")
        .with("text:note-class", class)
        .with("style:num-format", num_format(settings.format))
        .with("text:start-value", settings.start.saturating_sub(1).to_string())
        .with("text:start-numbering-at", restart)
}
