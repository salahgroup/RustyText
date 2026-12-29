//! What the model has no field for, so that saving does not lose it.
//!
//! Pieces of XML travel in [`rt_document::Inline::Unknown`]. Whole package parts (macros, theme, charts, custom XML)
//! travel in [`rt_document::Document::parts`] under their own names; keys starting with `docx:` are notes of our own.

use crate::opc::{Package, Relationship, Relationships, rels_name};
use crate::xml::{Element, Node};
use rt_core::Result;
use rt_document::Media;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Marker formats of `Inline::Unknown`.
pub(crate) mod marker {
    /// A child of a run, such as a symbol or an embedded object.
    pub const RUN: &str = "docx:run";
    /// A child of a paragraph, such as an equation.
    pub const PARAGRAPH: &str = "docx:p";
    /// Start of an inline content control; the XML holds its properties.
    pub const SDT_START: &str = "docx:sdt-start";
    pub const SDT_END: &str = "docx:sdt-end";
    /// A content control around whole paragraphs and tables, such as a table of contents.
    pub const BLOCK_SDT_START: &str = "docx:block-sdt-start";
    pub const BLOCK_SDT_END: &str = "docx:block-sdt-end";
    /// A field kept open around editable content; the XML is its instruction.
    pub const FIELD_START: &str = "docx:field-start";
    pub const FIELD_END: &str = "docx:field-end";
    /// Children of `w:pPr` the model cannot hold, such as a tracked paragraph mark.
    pub const PPR: &str = "docx:ppr";
}

const OWN: &str = "docx:";
const COMPAT: &str = "docx:compat";
const BACKGROUND: &str = "docx:background";
const ROOT_RELS: &str = "docx:rels";
const MAIN_TYPE: &str = "docx:main-type";
/// Relationship types of the main part whose targets are carried along untouched.
const CARRIED: &[&str] = &["theme", "vbaProject", "customXml", "webSettings", "fontTable", "glossaryDocument", "keyMapCustomizations"];

pub(crate) type Parts = BTreeMap<String, Arc<Media>>;

fn store(parts: &mut Parts, name: &str, mime: &str, bytes: Vec<u8>) {
    parts.insert(name.to_owned(), Arc::new(Media { mime: mime.to_owned(), bytes }));
}

/// Copies a part and everything it refers to.
pub(crate) fn keep_part(package: &Package, name: &str, parts: &mut Parts) -> Result<()> {
    let mut pending = vec![name.to_owned()];
    while let Some(name) = pending.pop() {
        let Some(bytes) = package.parts.get(&name) else { continue };
        if parts.contains_key(&name) {
            continue;
        }
        store(parts, &name, package.content_type(&name), bytes.clone());
        let rels = rels_name(&name);
        if let Some(bytes) = package.parts.get(&rels) {
            store(parts, &rels, "", bytes.clone());
            pending.extend(package.relationships(&name)?.into_iter().filter(|r| !r.external).map(|r| r.target));
        }
    }
    Ok(())
}

/// Carries the parts of the main document that the model does not describe.
pub(crate) fn keep_main(package: &Package, main: &str, rels: &[Relationship], parts: &mut Parts) -> Result<()> {
    let mut list = String::new();
    for r in rels.iter().filter(|r| !r.external && CARRIED.contains(&r.short_kind())) {
        keep_part(package, &r.target, parts)?;
        list.push_str(&format!("{}\t{}\n", r.kind, r.target));
    }
    store(parts, ROOT_RELS, "", list.into_bytes());
    store(parts, MAIN_TYPE, package.content_type(main), Vec::new());
    Ok(())
}

/// Puts every carried part back into a package.
pub(crate) fn restore_parts(parts: &Parts, package: &mut Package, macros: bool) {
    let safe = |n: &str| !n.starts_with(OWN) && !n.starts_with('/') && !n.split('/').any(|s| s == "..");
    let is_macro = |n: &str, m: &Media| m.mime.to_ascii_lowercase().contains("vba") || n.ends_with("vbaProject.bin.rels");
    for (name, part) in parts.iter().filter(|p| safe(p.0) && (macros || !is_macro(p.0, p.1))) {
        package.add(name, &part.mime, part.bytes.clone());
    }
}

/// Relationship type and target of the carried parts of the main document.
pub(crate) fn main_relationships(parts: &Parts) -> Vec<(String, String)> {
    let Some(list) = parts.get(ROOT_RELS) else { return Vec::new() };
    let text = String::from_utf8_lossy(&list.bytes);
    text.lines()
        .filter_map(|l| l.split_once('\t'))
        .filter(|(_, target)| parts.contains_key(*target))
        .map(|(k, t)| (k.to_owned(), t.to_owned()))
        .collect()
}

/// How the file that was read spoke of compatibility, which changes how its text is laid out.
pub(crate) enum Compat {
    /// The document never was a `.docx`.
    New,
    NoSettingsPart,
    /// The `w:compat` of the settings, if there was one.
    Settings(Option<Element>),
}

pub(crate) fn keep_compat(settings: Option<&Element>, parts: &mut Parts) {
    let xml = match settings {
        None => "none".to_owned(),
        Some(s) => s.child("w:compat").map(|c| crate::xml::fragment(c, &[])).unwrap_or_default(),
    };
    store(parts, COMPAT, "", xml.into_bytes());
}

pub(crate) fn compat(parts: &Parts) -> Compat {
    match parts.get(COMPAT).map(|m| m.bytes.as_slice()) {
        None => Compat::New,
        Some(b"none") => Compat::NoSettingsPart,
        Some(xml) => Compat::Settings(crate::xml::parse(xml, COMPAT).ok().filter(|e| e.name == "w:compat")),
    }
}

/// A page background richer than a colour, such as a picture, kept whole.
pub(crate) fn keep_background(background: &Element, package: &Package, rels: &Relationships, parts: &mut Parts) -> Result<()> {
    let mut copy = background.clone();
    if copy.elements().next().is_some() {
        detach(&mut copy, package, rels, parts)?;
        store(parts, BACKGROUND, "", crate::xml::fragment(&copy, &[]).into_bytes());
    }
    Ok(())
}

pub(crate) fn background(parts: &Parts) -> Option<Element> {
    let bytes = &parts.get(BACKGROUND)?.bytes;
    crate::xml::parse(bytes, BACKGROUND).ok().filter(|e| e.name == "w:background")
}

/// Content type the main part had, to keep templates and macro documents what they were.
pub(crate) fn main_type(parts: &Parts) -> Option<&str> {
    parts.get(MAIN_TYPE).map(|m| m.mime.as_str()).filter(|m| m.contains("main+xml"))
}

fn each_reference(element: &mut Element, change: &mut dyn FnMut(&str) -> Option<String>) {
    for (key, value) in &mut element.attrs {
        if key.starts_with("r:")
            && let Some(new) = change(value)
        {
            *value = new;
        }
    }
    for child in &mut element.children {
        if let Node::Element(e) = child {
            each_reference(e, change);
        }
    }
}

/// Replaces relationship identifiers, which mean nothing outside their part, by what they point to.
pub(crate) fn detach(element: &mut Element, package: &Package, rels: &Relationships, parts: &mut Parts) -> Result<()> {
    let mut targets = Vec::new();
    each_reference(element, &mut |id| {
        let r = rels.get(id)?;
        let how = if r.external { "ext" } else { "part" };
        if !r.external {
            targets.push(r.target.clone());
        }
        Some(format!("{how}:{}|{}", r.kind, r.target))
    });
    targets.iter().try_for_each(|t| keep_part(package, t, parts))
}

/// The reverse of [`detach`]: `add` creates a relationship and returns its identifier.
pub(crate) fn attach(element: &mut Element, add: &mut dyn FnMut(&str, &str, bool) -> String) {
    each_reference(element, &mut |value| {
        let (how, rest) = value.split_once(':')?;
        let (kind, target) = rest.split_once('|')?;
        matches!(how, "ext" | "part").then(|| add(kind, target, how == "ext"))
    });
}
