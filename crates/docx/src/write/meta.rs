//! `settings.xml` and the document properties.

use super::props::{flag, val};
use crate::keep::{self, Compat};
use crate::names::{NUMBER_FORMATS, name};
use crate::xml::{Element, Node};
use rt_core::Length;
use rt_document::{Document, Metadata, NoteSettings, Restart, Settings};

fn note_properties(element: &str, note: &str, s: &NoteSettings) -> Element {
    let mut e = Element::new(element);
    e.push(val("w:numFmt", name(NUMBER_FORMATS, &s.format).unwrap_or("decimal")));
    e.push(val("w:numStart", s.start.max(1)));
    if s.restart != Restart::Never {
        e.push(val("w:numRestart", if s.restart == Restart::EachPage { "eachPage" } else { "eachSect" }));
    }
    for id in [-1, 0] {
        e.push(Element::new(note).with("w:id", id));
    }
    e
}

/// Makes `compat` ask for `mode`; adds the request only when `add` says the mode must be stated.
fn with_mode(mut compat: Element, mode: u16, add: bool) -> Element {
    let is_mode = |e: &Element| e.name == "w:compatSetting" && e.attr("w:name") == Some("compatibilityMode");
    let stated = compat.children.iter_mut().find_map(|n| match n {
        Node::Element(e) if is_mode(e) => e.attrs.iter_mut().find(|a| a.0 == "w:val"),
        _ => None,
    });
    match stated {
        Some(val) => val.1 = mode.to_string(),
        None if add => {
            let setting = Element::new("w:compatSetting")
                .with("w:name", "compatibilityMode")
                .with("w:uri", "http://schemas.microsoft.com/office/word")
                .with("w:val", mode);
            compat.push(setting);
        }
        None => {}
    }
    compat
}

/// False to leave the part out, as the file that was read did: its mere presence changes the layout.
pub(super) fn needs_settings(document: &Document, has_background: bool) -> bool {
    let nothing = Settings {
        default_tab: Length::twips(720),
        language: document.settings.language.clone(),
        compatibility: 12,
        ..Settings::default()
    };
    has_background || document.settings != nothing || !matches!(keep::compat(&document.parts), Compat::NoSettingsPart)
}

pub(super) fn settings(document: &Document, has_background: bool) -> Element {
    let s = &document.settings;
    let mut e = Element::new("w:settings");
    if has_background {
        e.push(Element::new("w:displayBackgroundShape"));
    }
    if s.track_changes {
        e.push(flag("w:trackRevisions", true));
    }
    e.push(val("w:defaultTabStop", s.default_tab.to_twips().max(1)));
    if s.hyphenate {
        e.push(flag("w:autoHyphenation", true));
    }
    if s.even_odd_headers {
        e.push(flag("w:evenAndOddHeaders", true));
    }
    e.push(note_properties("w:footnotePr", "w:footnote", &s.footnotes));
    e.push(note_properties("w:endnotePr", "w:endnote", &s.endnotes));
    match keep::compat(&document.parts) {
        Compat::Settings(kept) => {
            let kept = kept.unwrap_or_else(|| Element::new("w:compat"));
            e.push_used(with_mode(kept, s.compatibility, s.compatibility != 12));
        }
        Compat::NoSettingsPart => e.push_used(with_mode(Element::new("w:compat"), s.compatibility, s.compatibility != 12)),
        Compat::New => e.push(with_mode(Element::new("w:compat"), s.compatibility, true)),
    }
    e.push(val("w:themeFontLang", &s.language.0));
    e
}

fn text(element: &str, value: &str) -> Element {
    Element::new(element).text_node(value)
}

pub(super) fn core(meta: &Metadata) -> Element {
    let mut e = Element::new("cp:coreProperties");
    let keywords = meta.keywords.join(", ");
    for (name, value) in [
        ("dc:title", &meta.title),
        ("dc:subject", &meta.subject),
        ("dc:creator", &meta.author),
        ("cp:keywords", &keywords),
        ("dc:description", &meta.description),
        ("cp:lastModifiedBy", &meta.last_author),
    ] {
        if !value.is_empty() {
            e.push(text(name, value));
        }
    }
    if meta.revision > 0 {
        e.push(text("cp:revision", &meta.revision.to_string()));
    }
    for (name, value) in [("dcterms:created", &meta.created), ("dcterms:modified", &meta.modified)] {
        if !value.is_empty() {
            e.push(text(name, value).with("xsi:type", "dcterms:W3CDTF"));
        }
    }
    e
}

pub(super) fn app(meta: &Metadata) -> Element {
    let mut e = Element::new("Properties").with("xmlns", "http://schemas.openxmlformats.org/officeDocument/2006/extended-properties");
    e.push(text("Application", "RustyText"));
    if meta.editing_minutes > 0 {
        e.push(text("TotalTime", &meta.editing_minutes.to_string()));
    }
    e
}

pub(super) fn custom(meta: &Metadata) -> Option<Element> {
    // `rt:` entries are notes of the importers, not properties of the document.
    let custom = meta.custom.iter().filter(|(name, _)| !name.starts_with("rt:"));
    custom.clone().next()?;
    let mut e = Element::new("Properties").with("xmlns", "http://schemas.openxmlformats.org/officeDocument/2006/custom-properties");
    for (pid, (name, value)) in (2..).zip(custom) {
        e.push(
            Element::new("property")
                .with("fmtid", "{D5CDD505-2E9C-101B-9397-08002B2CF9AE}")
                .with("pid", pid)
                .with("name", name)
                .child_el(text("vt:lpwstr", value)),
        );
    }
    Some(e)
}
