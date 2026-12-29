//! From a [`Document`] to a package.

mod assemble;
mod drawing;
mod meta;
mod notes;
mod numbering;
mod paragraph;
mod props;
mod ranges;
mod section;
mod styles;
mod table;

use crate::keep::{self, marker};
use crate::opc::{Package, Relationships};
use crate::xml::{self, Element};
use ranges::{Key, Ranges};
use rt_core::{Error, Result};
use rt_document::{Block, CommentId, Document, Inline, ListId, ListRef, MediaId, NoteId, NoteKind, Paragraph};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
const STRICT_OFFICE: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships/";
const BASE: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.";

struct Writer<'a> {
    document: &'a Document,
    package: Package,
    /// Relationships of the part being written.
    rels: Relationships,
    ranges: Ranges,
    note_ids: HashMap<NoteId, (NoteKind, u32)>,
    reply_map: HashMap<CommentId, Vec<CommentId>>,
    bookmarks: HashMap<String, u32>,
    images: HashMap<MediaId, String>,
    restarts: numbering::Restarts,
    /// Identifiers of drawings, bookmarks and revisions.
    id: u32,
    /// Identifiers met in kept fragments.
    kept_ids: HashSet<String>,
    /// Range boundaries already written, as (is the end, range): Word wants each once.
    written: HashSet<(bool, Key)>,
    /// Faces named by the text, for the font table.
    fonts: BTreeSet<String>,
    headers: u32,
}

/// Properties of the content controls a paragraph opens, and how many it closes.
fn block_controls(p: &Paragraph) -> (Vec<&str>, usize) {
    let mut open = Vec::new();
    let mut close = 0;
    for inline in &p.inlines {
        match inline {
            Inline::Unknown { format, xml, .. } if format == marker::BLOCK_SDT_START => open.push(xml.as_str()),
            Inline::Unknown { format, .. } if format == marker::BLOCK_SDT_END => close += 1,
            _ => {}
        }
    }
    (open, close)
}

impl Writer<'_> {
    fn next_id(&mut self) -> u32 {
        self.id += 1;
        self.id
    }

    fn relate(&mut self, kind: &str, target: &str, external: bool) -> String {
        self.rels.relate(kind, target, external)
    }

    /// Gives the references of a kept fragment identifiers of the current part.
    fn attach(&mut self, element: &mut Element) {
        keep::attach(element, &mut |kind, target, external| {
            let kind = kind.replace(STRICT_OFFICE, OFFICE);
            self.relate(&kind, target, external)
        });
    }

    fn bookmark_id(&mut self, name: &str) -> u32 {
        if let Some(id) = self.bookmarks.get(name) {
            return *id;
        }
        let id = self.next_id();
        self.bookmarks.insert(name.to_owned(), id);
        id
    }

    /// The `w:numId` of a paragraph, a new one when it restarts the count.
    fn number_of(&mut self, list: &ListRef) -> u32 {
        let Some(start) = list.restart else { return list.list.0 };
        let next = self.document.lists.keys().next_back().map_or(0, |l| l.0).saturating_add(1 + self.restarts.len() as u32);
        *self.restarts.entry((list.list, list.level, start)).or_insert(next)
    }

    /// Writes a part with its own relationships.
    fn part(&mut self, name: &str, content_type: &str, build: impl FnOnce(&mut Self) -> Result<Element>) -> Result<()> {
        let outer = std::mem::take(&mut self.rels);
        let built = build(self);
        let rels = std::mem::replace(&mut self.rels, outer);
        let root = built?;
        self.package.add(name, content_type, xml::document(root));
        self.package.set_relationships(name, rels.all());
        Ok(())
    }

    /// The part holding a picture of the document.
    fn image_part(&mut self, id: &MediaId) -> Option<String> {
        if let Some(part) = self.images.get(id) {
            return Some(part.clone());
        }
        let media = self.document.media.get(id)?;
        let extension = match media.mime.as_str() {
            "image/png" => "png",
            "image/jpeg" => "jpeg",
            "image/gif" => "gif",
            "image/bmp" => "bmp",
            "image/tiff" => "tiff",
            "image/svg+xml" => "svg",
            "image/x-emf" => "emf",
            "image/x-wmf" => "wmf",
            "image/webp" => "webp",
            _ => "bin",
        };
        // A picture that came from a `.docx` keeps its name.
        let own = id.0.strip_prefix("word/media/").filter(|n| !n.is_empty() && !n.contains(['/', '\\']) && !n.starts_with('.'));
        let mut part = own.map_or_else(String::new, |_| id.0.clone());
        let mut number = self.images.len() + 1;
        while part.is_empty() || self.package.parts.contains_key(&part) {
            part = format!("word/media/image{number}.{extension}");
            number += 1;
        }
        self.package.add(&part, &media.mime, media.bytes.clone());
        self.images.insert(id.clone(), part.clone());
        Some(part)
    }

    /// Paragraphs and tables, grouped in their content controls.
    fn blocks(&mut self, blocks: &[Arc<Block>], mut section: Option<Element>) -> Result<Vec<Element>> {
        let mut levels: Vec<(Option<Element>, Vec<Element>)> = vec![(None, Vec::new())];
        for (i, block) in blocks.iter().enumerate() {
            let (opens, closes) = block.as_paragraph().map(block_controls).unwrap_or_default();
            for xml in opens {
                let mut control = xml::parse_fragment(xml)?;
                self.attach(&mut control);
                levels.push((Some(control), Vec::new()));
            }
            let written = match &**block {
                Block::Paragraph(p) => self.paragraph(p, section.take_if(|_| i + 1 == blocks.len()))?,
                // Word refuses a table without a cell.
                Block::Table(t) if t.rows.iter().all(|r| r.cells.is_empty()) => Vec::new(),
                Block::Table(t) => vec![self.table(t)?],
            };
            if let Some(level) = levels.last_mut() {
                level.1.extend(written);
            }
            for _ in 0..closes {
                close_control(&mut levels);
            }
        }
        while levels.len() > 1 {
            close_control(&mut levels);
        }
        let mut out = levels.pop().map(|l| l.1).unwrap_or_default();
        // A section ends in the properties of a paragraph: one is needed after a table.
        if let Some(section) = section {
            out.push(Element::new("w:p").child_el(Element::new("w:pPr").child_el(section)));
        }
        Ok(out)
    }

    fn body(&mut self) -> Result<Element> {
        let mut body = Element::new("w:body");
        let count = self.document.sections.len();
        let document = self.document;
        for (i, section) in document.sections.iter().enumerate() {
            let properties = self.section_properties(section)?;
            if i + 1 < count {
                self.blocks(&section.blocks, Some(properties))?.into_iter().for_each(|b| body.push(b));
            } else {
                self.blocks(&section.blocks, None)?.into_iter().for_each(|b| body.push(b));
                self.orphan_comments(&mut body);
                body.push(properties);
            }
        }
        Ok(body)
    }

    /// Comments no text points to still need a reference, or they are lost.
    fn orphan_comments(&mut self, body: &mut Element) {
        let orphans: Vec<CommentId> = self.document.comments.keys().copied().filter(|id| !self.ranges.has(&Key::Comment(*id))).collect();
        if orphans.is_empty() {
            return;
        }
        let mut p = Element::new("w:p");
        orphans.into_iter().for_each(|id| p.push(self.comment_reference(id)));
        body.push(p);
    }

    fn main_document(&mut self) -> Result<Element> {
        let body = self.body()?;
        let mut root = Element::new("w:document").with("mc:Ignorable", "w14 wp14");
        let color = self.document.sections.first().and_then(|s| s.page.background).map(crate::values::hex_out);
        match keep::background(&self.document.parts) {
            // The kept one, unless the colour was changed since.
            Some(mut kept) if kept.attr("w:color").and_then(crate::values::hex).map(crate::values::hex_out) == color => {
                self.attach(&mut kept);
                root.push(kept);
            }
            _ => root.children.extend(color.map(|c| crate::xml::Node::Element(Element::new("w:background").with("w:color", c)))),
        }
        root.push(body);
        Ok(root)
    }

    fn simple_part(&mut self, name: &str, root: Element) -> Result<()> {
        let part = format!("word/{name}.xml");
        self.part(&part, &format!("{BASE}{name}+xml"), |_| Ok(root))?;
        self.relate(&format!("{OFFICE}{name}"), &part, false);
        Ok(())
    }

    /// Lists the faces used by a document that did not come from a `.docx`.
    fn font_table(&mut self) -> Result<()> {
        // A document that was a `.docx` keeps what it had.
        if !matches!(keep::compat(&self.document.parts), keep::Compat::New) {
            return Ok(());
        }
        let styles = &self.document.styles;
        let named = styles.styles.values().map(|s| &s.char).chain([&styles.default_char]).filter_map(|c| c.font.clone());
        self.fonts.extend(named);
        let mut root = Element::new("w:fonts");
        self.fonts.iter().filter(|f| !f.is_empty()).for_each(|f| root.push(Element::new("w:font").with("w:name", f)));
        self.simple_part("fontTable", root)
    }

    fn package_relationships(&mut self, main: &str) {
        let meta = &self.document.meta;
        let mut parts = vec![
            (format!("{OFFICE}officeDocument"), main.to_owned()),
            ("http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties".into(), "docProps/core.xml".into()),
            (format!("{OFFICE}extended-properties"), "docProps/app.xml".into()),
        ];
        let core = "application/vnd.openxmlformats-package.core-properties+xml";
        self.package.add("docProps/core.xml", core, xml::document(meta::core(meta)));
        let app = "application/vnd.openxmlformats-officedocument.extended-properties+xml";
        self.package.add("docProps/app.xml", app, xml::document(meta::app(meta)));
        if let Some(custom) = meta::custom(meta) {
            let kind = "application/vnd.openxmlformats-officedocument.custom-properties+xml";
            self.package.add("docProps/custom.xml", kind, xml::document(custom));
            parts.push((format!("{OFFICE}custom-properties"), "docProps/custom.xml".into()));
        }
        self.rels = Relationships::default();
        parts.iter().for_each(|(kind, target)| {
            self.relate(kind, target, false);
        });
        let rels = std::mem::take(&mut self.rels);
        self.package.set_relationships("", rels.all());
    }

    /// Macros, theme and the other parts carried from the file that was read.
    fn carried_parts(&mut self, macros: bool) -> Result<()> {
        keep::restore_parts(&self.document.parts, &mut self.package, macros);
        for (kind, target) in keep::main_relationships(&self.document.parts) {
            if !macros && kind.ends_with("/vbaProject") {
                continue;
            }
            // A strict part must become transitional like everything around it.
            let strict = self.package.parts.get(&target).filter(|b| b.windows(13).any(|w| w == b"purl.oclc.org"));
            if let Some(bytes) = strict.filter(|_| target.ends_with(".xml")) {
                let converted = xml::document(xml::parse(bytes, &target)?);
                self.package.parts.insert(target.clone(), converted);
            }
            self.relate(&kind.replace(STRICT_OFFICE, OFFICE), &target, false);
        }
        Ok(())
    }
}

/// Content type of the main part: the one asked for, else the one of the file that was read.
fn main_kind(document: &Document, extension: Option<&str>) -> String {
    const MACRO: &str = "application/vnd.ms-word.";
    match extension {
        None => keep::main_type(&document.parts).map_or_else(|| format!("{BASE}document.main+xml"), str::to_owned),
        Some("docm") => format!("{MACRO}document.macroEnabled.main+xml"),
        Some("dotm") => format!("{MACRO}template.macroEnabledTemplate.main+xml"),
        Some("dotx") => format!("{BASE}template.main+xml"),
        Some(_) => format!("{BASE}document.main+xml"),
    }
}

fn close_control(levels: &mut Vec<(Option<Element>, Vec<Element>)>) {
    if levels.len() < 2 {
        return;
    }
    let Some((control, content)) = levels.pop() else { return };
    if let (Some(mut control), Some(parent)) = (control, levels.last_mut()) {
        let mut inner = Element::new("w:sdtContent");
        content.into_iter().for_each(|c| inner.push(c));
        control.push(inner);
        parent.1.push(control);
    }
}

fn note_ids(document: &Document) -> HashMap<NoteId, (NoteKind, u32)> {
    let mut next = (0, 0);
    let number = |(id, note): (&NoteId, &Arc<rt_document::Note>)| {
        let n = if note.kind == NoteKind::Footnote { &mut next.0 } else { &mut next.1 };
        *n += 1;
        (*id, (note.kind, *n))
    };
    document.notes.iter().map(number).collect()
}

/// Replies without a range of their own, and where the ranges are.
fn comment_ranges(document: &Document) -> (Ranges, HashMap<CommentId, Vec<CommentId>>) {
    let mut ranges = Ranges::of(document);
    let mut replies: BTreeMap<CommentId, Vec<CommentId>> = BTreeMap::new();
    for (id, comment) in &document.comments {
        let Some(parent) = comment.parent.filter(|p| ranges.has(&Key::Comment(*p))) else { continue };
        if !ranges.has(&Key::Comment(*id)) {
            replies.entry(parent).or_default().push(*id);
            ranges.alias(Key::Comment(*id), &Key::Comment(parent));
        }
    }
    (ranges, replies.into_iter().collect())
}

pub(crate) fn write_package(document: &Document, extension: Option<&str>) -> Result<Vec<u8>> {
    if document.sections.is_empty() {
        return Err(Error::invalid("document", "no section"));
    }
    let (ranges, reply_map) = comment_ranges(document);
    let mut w = Writer {
        document,
        package: Package::default(),
        rels: Relationships::default(),
        ranges,
        note_ids: note_ids(document),
        reply_map,
        bookmarks: HashMap::new(),
        images: HashMap::new(),
        restarts: Default::default(),
        // Comments keep their own numbers: the others start above them.
        id: document.comments.keys().next_back().map_or(0, |c| c.0.min(1 << 30)).max(ranges::largest_kept_id(document)),
        kept_ids: HashSet::new(),
        written: HashSet::new(),
        fonts: BTreeSet::new(),
        headers: 0,
    };
    let kind = main_kind(document, extension);
    w.carried_parts(kind.contains("macroEnabled"))?;
    let main = "word/document.xml";
    // Relationships of the carried parts are already in place.
    let root = w.main_document()?;
    w.simple_part("styles", styles::styles(&document.styles))?;
    w.notes(NoteKind::Footnote)?;
    w.notes(NoteKind::Endnote)?;
    w.comments()?;
    // Restarts are only known once every paragraph is written.
    if document.lists.keys().any(|l| *l != ListId(0)) {
        let numbering = numbering::numbering(&document.lists, &document.styles, &w.restarts);
        w.simple_part("numbering", numbering)?;
    }
    let background = document.sections.first().is_some_and(|s| s.page.background.is_some()) || keep::background(&document.parts).is_some();
    if meta::needs_settings(document, background) {
        w.simple_part("settings", meta::settings(document, background))?;
    }
    w.font_table()?;
    let rels = std::mem::take(&mut w.rels);
    w.package.add(main, &kind, xml::document(root));
    w.package.set_relationships(main, rels.all());
    w.package_relationships(main);
    w.package.save()
}
