//! From a [`Document`] to the XML parts of an OpenDocument text.

mod drawing;
mod fields;
mod lists;
mod page;
mod paragraph;
mod prepare;
mod styles;
mod table;

use crate::common::xml::{Element, NAMESPACES, Node};
use crate::common::{meta, package};
use crate::text::image;
use base64::Engine;
use rt_core::Result;
use rt_document::{Document, MediaId};
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap};

const MIME: &str = "application/vnd.oasis.opendocument.text";

/// Layout rules of a new LibreOffice document; without them it falls back to those of old versions.
const LAYOUT: &[(&str, bool)] = &[
    ("ApplyUserData", true),
    ("AddExternalLeading", true),
    ("AddParaTableSpacing", true),
    ("AddParaTableSpacingAtStart", true),
    ("AddParaSpacingToTableCells", true),
    ("AddParaLineSpacingToTableCells", true),
    ("UseFormerLineSpacing", false),
    ("TabsRelativeToIndent", true),
    ("TabOverflow", true),
    ("TabAtLeftIndentForParagraphsInList", false),
    ("IgnoreFirstLineIndentInNumbering", false),
    ("PropLineSpacingShrinksFirstLine", true),
];

/// The file to produce.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    Template,
    Flat,
}

/// Automatic styles of one part, each written once however often it is used.
#[derive(Default)]
struct Pool {
    elements: Vec<Element>,
    names: HashMap<String, String>,
    counts: HashMap<&'static str, usize>,
    /// Sets the names of `styles.xml` apart from those of `content.xml`.
    mark: &'static str,
}

impl Pool {
    fn new(mark: &'static str) -> Self {
        Self { mark, ..Self::default() }
    }

    /// Name of a style equal to `element`, which has no name yet.
    fn intern(&mut self, prefix: &'static str, mut element: Element) -> String {
        let key = element.to_xml();
        if let Some(name) = self.names.get(&key) {
            return name.clone();
        }
        let count = self.counts.entry(prefix).or_default();
        *count += 1;
        let name = format!("{}{prefix}{count}", self.mark);
        element.attrs.insert(0, ("style:name".into(), name.clone()));
        self.elements.push(element);
        self.names.insert(key, name.clone());
        name
    }

    /// Adds a style which already has its name.
    fn keep(&mut self, element: Element) {
        let key = element.to_xml();
        if let Entry::Vacant(slot) = self.names.entry(key) {
            slot.insert(element.attr("style:name").unwrap_or_default().into());
            self.elements.push(element);
        }
    }
}

struct Writer<'a> {
    doc: &'a Document,
    kind: Kind,
    auto: Pool,
    changes: Vec<Element>,
    sequences: BTreeSet<String>,
    user_fields: BTreeMap<String, Element>,
    variables: BTreeMap<String, Element>,
    /// Path in the package of each media.
    paths: BTreeMap<&'a MediaId, String>,
    tables: usize,
    /// Media already written inside a picture element of a flat file.
    inlined: BTreeSet<MediaId>,
    /// Depth of notes, comments and frames, to stop documents that contain themselves.
    depth: usize,
}

/// Paths a picture must not take.
fn usable(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.ends_with('/')
        && !path.contains('\\')
        && !path.split('/').any(|part| part == ".." || part == "." || part.is_empty())
        && !matches!(path, "mimetype" | "content.xml" | "styles.xml" | "meta.xml" | "settings.xml")
        && !path.starts_with("META-INF/")
}

fn media_paths(doc: &Document) -> BTreeMap<&MediaId, String> {
    let mut n = 0;
    doc.media
        .iter()
        .map(|(id, media)| {
            if usable(&id.0) {
                return (id, id.0.clone());
            }
            loop {
                n += 1;
                let path = format!("Pictures/r{n}.{}", image::extension(&media.mime));
                if !doc.media.contains_key(&MediaId(path.clone())) {
                    break (id, path);
                }
            }
        })
        .collect()
}

pub fn document(doc: &Document, kind: Kind) -> Result<Vec<u8>> {
    let mut w = Writer {
        doc,
        kind,
        auto: Pool::new(""),
        changes: Vec::new(),
        sequences: BTreeSet::new(),
        user_fields: BTreeMap::new(),
        variables: BTreeMap::new(),
        paths: media_paths(doc),
        tables: 0,
        inlined: BTreeSet::new(),
        depth: 0,
    };
    // Master pages have their own automatic styles, in their own part.
    let content_pool = std::mem::replace(&mut w.auto, Pool::new("M"));
    let master_pool = std::mem::replace(&mut w.auto, content_pool);
    let mut body = w.body();
    let content_pool = std::mem::replace(&mut w.auto, master_pool);
    let masters = w.master_pages();
    let master_pool = std::mem::replace(&mut w.auto, content_pool);
    let content_pool = std::mem::take(&mut w.auto);
    w.declarations(&mut body);
    let styles = w.common_styles();
    let parts = Parts { body, styles, masters, content_auto: content_pool.elements, master_auto: master_pool.elements };
    w.assemble(parts)
}

struct Parts {
    body: Element,
    styles: Element,
    masters: Element,
    content_auto: Vec<Element>,
    master_auto: Vec<Element>,
}

fn list(name: &str, elements: Vec<Element>) -> Element {
    Element { name: name.into(), attrs: Vec::new(), children: elements.into_iter().map(Node::Element).collect() }
}

fn root(name: &str, children: Vec<Element>) -> Element {
    let mut root = Element::new(name);
    for (prefix, uri) in NAMESPACES {
        root.set(&format!("xmlns:{prefix}"), *uri)
    }
    root.set("office:version", "1.3");
    root.children = children.into_iter().map(Node::Element).collect();
    root
}

fn xml(element: &Element) -> Vec<u8> {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    element.write(&mut out);
    out.into_bytes()
}

/// Declarations of every font the styles below name.
fn font_faces<'e>(elements: impl Iterator<Item = &'e Element>) -> Element {
    fn walk<'e>(e: &'e Element, names: &mut BTreeSet<&'e str>) {
        for (key, value) in &e.attrs {
            if key.starts_with("style:font-name") {
                names.insert(value);
            }
        }
        e.elements().for_each(|c| walk(c, names))
    }
    let mut names = BTreeSet::new();
    elements.for_each(|e| walk(e, &mut names));
    let faces = names.into_iter().map(|name| {
        let family = if name.contains(' ') { format!("'{name}'") } else { name.to_owned() };
        Element::new("style:font-face").with("style:name", name).with("svg:font-family", family)
    });
    list("office:font-face-decls", faces.collect())
}

/// Media type of an embedded sub-document, told by its content.
fn object_type(content: &[u8]) -> &'static str {
    let has = |needle: &[u8]| content.windows(needle.len()).take(4096).any(|w| w == needle);
    if has(b"MathML") {
        "application/vnd.oasis.opendocument.formula"
    } else if has(b"office:chart") {
        "application/vnd.oasis.opendocument.chart"
    } else {
        "application/vnd.oasis.opendocument.text"
    }
}

impl Writer<'_> {
    fn settings(&self) -> Element {
        let item = |(name, value): (&str, bool)| {
            let mut item = Element::new("config:config-item").with("config:name", name).with("config:type", "boolean");
            item.text_node(&value.to_string());
            item
        };
        let record = ("RecordChanges", self.doc.settings.track_changes);
        let word = self.doc.meta.custom.contains_key("rt:collapse-spacing") && !self.doc.meta.custom.contains_key("rt:add-spacing");
        let layout = LAYOUT.iter().map(|&(name, on)| (name, on && !(word && name == "AddParaTableSpacing")));
        let items = layout.chain([record]).map(item).collect();
        let set = list("config:config-item-set", items).with("config:name", "ooo:configuration-settings");
        list("office:settings", vec![set])
    }

    fn assemble(&self, parts: Parts) -> Result<Vec<u8>> {
        let Parts { body, styles, masters, content_auto, master_auto } = parts;
        let body = list("office:body", vec![body]);
        let mut meta = self.doc.meta.clone();
        meta.custom.remove(page::BALANCE_COLUMNS);
        let meta = meta::write(&meta);
        let mime = if self.kind == Kind::Template { format!("{MIME}-template") } else { MIME.to_owned() };
        if self.kind == Kind::Flat {
            let auto: Vec<Element> = content_auto.into_iter().chain(master_auto).collect();
            let fonts = font_faces(auto.iter().chain([&styles]));
            let children = vec![meta, self.settings(), fonts, styles, list("office:automatic-styles", auto), masters, body];
            let mut flat = root("office:document", children).with("office:mimetype", mime);
            // What no picture element holds, such as sub-documents, has no element of its own in a flat file.
            for (id, media) in self.doc.media.iter().filter(|(id, _)| !self.inlined.contains(id)) {
                let mut e = Element::new("rt:media").with("rt:path", id.0.clone());
                e.text_node(&base64::engine::general_purpose::STANDARD.encode(&media.bytes));
                flat.push(e)
            }
            return Ok(xml(&flat));
        }
        let fonts = font_faces(content_auto.iter());
        let content = root("office:document-content", vec![fonts, list("office:automatic-styles", content_auto), body]);
        let fonts = font_faces(master_auto.iter().chain([&styles]));
        let styles = root("office:document-styles", vec![fonts, styles, list("office:automatic-styles", master_auto), masters]);
        let parts = [
            ("content.xml", xml(&content)),
            ("styles.xml", xml(&styles)),
            ("meta.xml", xml(&root("office:document-meta", vec![meta]))),
            ("settings.xml", xml(&root("office:document-settings", vec![self.settings()]))),
        ];
        let mut members: Vec<(String, String, &[u8])> =
            parts.iter().map(|(name, data)| ((*name).into(), "text/xml".into(), data.as_slice())).collect();
        let mut folders = Vec::new();
        for (id, path) in &self.paths {
            let Some(media) = self.doc.media.get(*id) else { continue };
            members.push((path.clone(), media.mime.clone(), &media.bytes));
            if let Some(folder) = path.strip_suffix("content.xml").filter(|f| !f.is_empty()) {
                folders.push((folder.to_owned(), object_type(&media.bytes).to_owned()));
            }
        }
        package::write(&mime, &members, &folders)
    }
}
