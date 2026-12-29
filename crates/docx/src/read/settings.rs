//! `settings.xml` and the document properties of `docProps`.

use crate::names::{NUMBER_FORMATS, variant};
use crate::values::{int, on, twips};
use crate::xml::Element;
use rt_core::Language;
use rt_document::{Metadata, NoteSettings, Restart, Settings};

pub(super) fn note_settings(e: &Element, settings: &mut NoteSettings) {
    if let Some(format) = e.child_val("w:numFmt").and_then(|v| variant(NUMBER_FORMATS, v)) {
        settings.format = format;
    }
    if let Some(start) = e.child_val("w:numStart").and_then(int) {
        settings.start = start.clamp(0, 100_000) as u32;
    }
    match e.child_val("w:numRestart") {
        Some("eachPage") => settings.restart = Restart::EachPage,
        Some("eachSect") => settings.restart = Restart::EachSection,
        Some(_) => settings.restart = Restart::Never,
        None => {}
    }
}

pub(super) fn settings(root: &Element, out: &mut Settings) {
    for e in root.elements() {
        match e.name.as_str() {
            "w:defaultTabStop" => out.default_tab = e.val().and_then(twips).filter(|t| t.0 > 0).unwrap_or(out.default_tab),
            "w:evenAndOddHeaders" => out.even_odd_headers = on(e.val()),
            "w:autoHyphenation" => out.hyphenate = on(e.val()),
            "w:trackRevisions" => out.track_changes = on(e.val()),
            "w:compat" => out.compatibility = compatibility(e),
            "w:footnotePr" => note_settings(e, &mut out.footnotes),
            "w:endnotePr" => note_settings(e, &mut out.endnotes),
            "w:themeFontLang" => {
                if let Some(v) = e.val() {
                    out.language = Language(v.into());
                }
            }
            _ => {}
        }
    }
}

/// Without the setting, Word behaves as Word 2007 did.
pub(super) const UNSTATED_COMPATIBILITY: u16 = 12;

fn compatibility(compat: &Element) -> u16 {
    let mode = compat.elements().find(|c| c.name == "w:compatSetting" && c.attr("w:name") == Some("compatibilityMode"));
    mode.and_then(|m| m.val()).and_then(int).map_or(UNSTATED_COMPATIBILITY, |v| v.clamp(11, 99) as u16)
}

/// `docProps/core.xml`, `app.xml` or `custom.xml`: the element names do not collide.
pub(super) fn metadata(root: &Element, meta: &mut Metadata) {
    for e in root.elements() {
        let text = e.text();
        match e.name.as_str() {
            "dc:title" => meta.title = text,
            "dc:subject" => meta.subject = text,
            "dc:creator" => meta.author = text,
            "dc:description" => meta.description = text,
            "cp:lastModifiedBy" => meta.last_author = text,
            "cp:keywords" => {
                meta.keywords = text.split([',', ';']).map(str::trim).filter(|k| !k.is_empty()).map(str::to_owned).collect();
            }
            "cp:revision" => meta.revision = int(&text).map_or(0, |v| v.clamp(0, i64::from(u32::MAX)) as u32),
            "dcterms:created" => meta.created = text,
            "dcterms:modified" => meta.modified = text,
            "TotalTime" => meta.editing_minutes = int(&text).map_or(0, |v| v.clamp(0, i64::from(u32::MAX)) as u32),
            "property" => {
                if let Some(name) = e.attr("name") {
                    meta.custom.insert(name.to_owned(), e.elements().next().map(Element::text).unwrap_or_default());
                }
            }
            _ => {}
        }
    }
}
