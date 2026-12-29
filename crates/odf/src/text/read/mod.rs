//! From the XML parts of an OpenDocument text to a [`Document`].

mod changes;
mod drawing;
mod fields;
mod lists;
pub(crate) mod page;
mod paragraph;
mod styles;
mod table;

use crate::common::chars::Fonts;
use crate::common::meta;
use crate::common::package::Package;
use crate::common::xml::{self, Element};
use base64::Engine;
use rt_core::{Error, Length, Result};
use rt_document::{Block, Comment, CommentId, Document, ListId, Note, NoteId, Section, StyleSheet};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

/// Most sections, table cells, marks and generated characters accepted.
const MAX_SECTIONS: usize = 10_000;
const MAX_CELLS: usize = 200_000;
const MAX_MARKS: usize = 200_000;
const MAX_REPEATED: usize = 4_000_000;
const MAX_PENDING: usize = 10_000;

/// The roots of the parts; a flat file has a single one holding everything.
pub struct Parts {
    pub content: Element,
    pub styles: Option<Element>,
    pub meta: Option<Element>,
    pub settings: Option<Element>,
}

/// Automatic styles of one part, by family then name.
pub type Automatic = HashMap<(String, String), Element>;

struct Reader<'a> {
    files: &'a Package,
    doc: Document,
    sheet: StyleSheet,
    fonts: Fonts,
    styles: styles::Index,
    auto: Automatic,
    lists: lists::Index,
    pages: page::Pages,
    changes: HashMap<String, changes::Change>,
    /// Names that have an end element: the others are points.
    ends: HashSet<String>,
    open: Vec<paragraph::Open>,
    /// Objects found between paragraphs, waiting for the next one.
    pending: Vec<Element>,
    /// Width available to what is being read: of the text, a cell or a frame.
    room: Length,
    /// Tables share the borders of neighbouring cells unless their style says otherwise.
    collapsing: bool,
    /// Declared value attributes of each user field.
    user_fields: HashMap<String, Vec<(String, String)>>,
    /// Last value given to each variable so far.
    variables: HashMap<String, String>,
    comment_names: HashMap<String, CommentId>,
    cells: usize,
    marks: usize,
    repeated: usize,
}

/// Where blocks go; only the body cuts them into sections.
struct Sink {
    blocks: Vec<Arc<Block>>,
    sections: Option<page::Builder>,
}

impl Sink {
    fn plain() -> Self {
        Self { blocks: Vec::new(), sections: None }
    }

    fn push(&mut self, block: Block) {
        self.blocks.push(Arc::new(block))
    }

    /// The blocks of a container, which must end with a paragraph.
    fn finish(mut self) -> Vec<Arc<Block>> {
        close(&mut self.blocks);
        self.blocks
    }
}

fn close(blocks: &mut Vec<Arc<Block>>) {
    if blocks.last().is_none_or(|b| b.as_table().is_some()) {
        blocks.push(Arc::new(Block::Paragraph(Default::default())))
    }
}

fn automatic(root: Option<&Element>) -> Automatic {
    let styles = root.and_then(|r| r.child("office:automatic-styles"));
    styles
        .into_iter()
        .flat_map(Element::elements)
        .filter_map(|e| {
            let family = match e.name.as_str() {
                "style:style" => e.attr("style:family")?,
                "text:list-style" => "list",
                "style:page-layout" => "page-layout",
                "number:date-style" | "number:time-style" => "date",
                _ => return None,
            };
            Some(((family.to_owned(), e.attr("style:name")?.to_owned()), e.clone()))
        })
        .collect()
}

pub fn document(parts: Parts, files: &Package) -> Result<Document> {
    let content = &parts.content;
    let body = content.child("office:body").and_then(|b| b.child("office:text"));
    let body = body.ok_or_else(|| Error::Unsupported("not an OpenDocument text".into()))?;
    let style_part = parts.styles.as_ref().unwrap_or(content);
    let mut reader = Reader {
        files,
        doc: Document::new(),
        sheet: StyleSheet::default(),
        fonts: Fonts::new(),
        styles: Default::default(),
        auto: Automatic::new(),
        lists: Default::default(),
        pages: Default::default(),
        changes: HashMap::new(),
        ends: HashSet::new(),
        open: Vec::new(),
        pending: Vec::new(),
        room: DEFAULT_WIDTH,
        collapsing: false,
        user_fields: HashMap::new(),
        variables: HashMap::new(),
        comment_names: HashMap::new(),
        cells: 0,
        marks: 0,
        repeated: 0,
    };
    reader.doc.sections.clear();
    if let Some(m) = parts.meta.as_ref().unwrap_or(content).child("office:meta") {
        reader.doc.meta = meta::read(m)
    }
    let masters = style_part.child("office:master-styles");
    reader.doc.settings.even_odd_headers = masters.is_some_and(|m| m.attr("rt:even-odd") == Some("true"));
    reader.settings(parts.settings.as_ref().unwrap_or(content));
    reader.font_faces(style_part);
    reader.font_faces(content);
    reader.common_styles(style_part);
    reader.pages.load(style_part, automatic(Some(style_part)));
    reader.auto = automatic(Some(content));
    reader.list_styles(content);
    reader.collect_ends(body);
    reader.collect_user_fields(body);
    reader.collect_changes(body)?;
    reader.body(body)?;
    reader.doc.styles = Arc::new(std::mem::take(&mut reader.sheet));
    reader.doc.lists = Arc::new(std::mem::take(&mut reader.lists.defs));
    reader.media()?;
    for e in content.elements().filter(|e| e.name == "rt:media") {
        let data = base64::engine::general_purpose::STANDARD.decode(e.text().trim());
        if let (Some(path), Ok(bytes)) = (e.attr("rt:path"), data) {
            drawing::add_media(&mut reader.doc.media, path, &bytes)
        }
    }
    Ok(reader.doc)
}

impl Reader<'_> {
    fn settings(&mut self, root: &Element) {
        fn find<'a>(e: &'a Element, name: &str) -> Option<&'a Element> {
            if e.attr("config:name") == Some(name) {
                return Some(e);
            }
            e.elements().find_map(|c| find(c, name))
        }
        if let Some(settings) = root.child("office:settings") {
            self.doc.settings.track_changes = find(settings, "RecordChanges").is_some_and(|e| e.text() == "true");
            // Set by LibreOffice on documents it took from Word.
            if find(settings, "AddParaTableSpacing").is_some_and(|e| e.text() == "false") {
                self.doc.meta.custom.insert("rt:collapse-spacing".into(), "true".into());
            }
        }
    }

    fn font_faces(&mut self, root: &Element) {
        let faces = root.child("office:font-face-decls").into_iter().flat_map(Element::elements);
        for face in faces {
            if let (Some(name), Some(family)) = (face.attr("style:name"), face.attr("svg:font-family")) {
                let family = family.split(',').next().unwrap_or(family).trim().trim_matches('\'');
                self.fonts.insert(name.to_owned(), family.to_owned());
            }
        }
    }

    fn collect_user_fields(&mut self, body: &Element) {
        let declarations = body.child("text:user-field-decls").into_iter().flat_map(Element::elements);
        for e in declarations.take(MAX_PENDING) {
            if let Some(name) = e.attr("text:name") {
                let values = e.attrs.iter().filter(|(k, _)| k.starts_with("office:")).cloned().collect();
                self.user_fields.insert(name.to_owned(), values);
            }
        }
    }

    fn collect_ends(&mut self, e: &Element) {
        if matches!(e.name.as_str(), "office:annotation-end" | "text:bookmark-end") {
            let name = e.attr("office:name").or_else(|| e.attr("text:name"));
            if let Some(name) = name {
                self.ends.insert(name.to_owned());
            }
        }
        e.elements().for_each(|c| self.collect_ends(c))
    }

    fn body(&mut self, body: &Element) -> Result<()> {
        let first = self.first_master(body);
        self.room = self.text_room(&first);
        let mut sink = Sink { blocks: Vec::new(), sections: Some(page::Builder::new(first)) };
        for element in body.elements() {
            self.block(element, &mut sink)?;
        }
        if !self.pending.is_empty() {
            self.paragraph_into(&Element::new("text:p"), None, &mut sink)?;
        }
        let builder = sink.sections.take().unwrap_or_else(|| page::Builder::new("Standard".into()));
        self.sections(builder, sink.blocks)
    }

    /// Reads one block level element into `sink`.
    fn block(&mut self, e: &Element, sink: &mut Sink) -> Result<()> {
        match e.name.as_str() {
            "text:p" | "text:h" => self.paragraph_into(e, None, sink)?,
            "text:list" => self.list(e, None, 0, sink)?,
            "text:numbered-paragraph" => self.numbered_paragraph(e, sink)?,
            "table:table" => self.table_into(e, sink)?,
            "text:section" => self.section(e, sink)?,
            "text:table-of-content"
            | "text:alphabetical-index"
            | "text:illustration-index"
            | "text:table-index"
            | "text:object-index"
            | "text:user-index"
            | "text:bibliography" => self.index(e, sink)?,
            "text:index-title" => {
                let mut shell = e.clone();
                shell.children.clear();
                self.wrapped(shell, &e.elements().collect::<Vec<_>>(), sink)?
            }
            // Frames anchored to a page sit between the paragraphs; they join the next one.
            name if name.starts_with("draw:") => {
                if self.pending.len() >= MAX_PENDING {
                    return Err(Error::TooLarge("too many frames without a paragraph".into()));
                }
                self.pending.push(e.clone())
            }
            "text:soft-page-break"
            | "text:tracked-changes"
            | "text:sequence-decls"
            | "text:variable-decls"
            | "text:user-field-decls"
            | "text:alphabetical-index-auto-mark-file"
            | "office:forms" => {}
            // Wrappers such as `text:index-title`: keep what is inside.
            _ => {
                for child in e.elements() {
                    self.block(child, sink)?;
                }
            }
        }
        Ok(())
    }

    /// Indexes and named sections have no place in the model: the content is read normally and a hidden
    /// object at its start remembers how to wrap it again.
    fn wrapped(&mut self, shell: Element, content: &[&Element], sink: &mut Sink) -> Result<()> {
        let start = sink.blocks.len();
        let sections_before = sink.sections.as_ref().map(page::Builder::len);
        for child in content {
            self.block(child, sink)?;
        }
        let count = sink.blocks.len().saturating_sub(start);
        if sink.sections.as_ref().map(page::Builder::len) != sections_before || count == 0 {
            return Ok(());
        }
        let shell = self.portable(shell.with("rt:count", count.to_string()));
        paragraph::prepend_marker(&mut sink.blocks, start, shell);
        Ok(())
    }

    fn index(&mut self, e: &Element, sink: &mut Sink) -> Result<()> {
        let mut shell = e.clone();
        shell.children.retain(|n| !matches!(n, xml::Node::Element(c) if c.name == "text:index-body"));
        let body: Vec<&Element> = e.child("text:index-body").into_iter().flat_map(Element::elements).collect();
        self.wrapped(shell, &body, sink)
    }

    fn next_note(&self, e: &Element) -> NoteId {
        let wanted = e.attr("text:id").and_then(|i| i.strip_prefix("ftn")).and_then(|n| n.parse().ok()).map(NoteId);
        match wanted {
            Some(id) if !self.doc.notes.contains_key(&id) => id,
            _ => NoteId(self.doc.notes.keys().next_back().map_or(0, |k| k.0.saturating_add(1))),
        }
    }

    fn add_note(&mut self, id: NoteId, note: Note) {
        self.doc.notes.insert(id, Arc::new(note));
    }

    fn next_comment(&self, name: Option<&str>) -> CommentId {
        match name.and_then(|n| n.strip_prefix("rt-c").or_else(|| n.strip_prefix("ro-c"))).and_then(|n| n.parse().ok()).map(CommentId) {
            Some(id) if !self.doc.comments.contains_key(&id) => id,
            _ => CommentId(self.doc.comments.keys().next_back().map_or(0, |k| k.0.saturating_add(1))),
        }
    }

    fn add_comment(&mut self, id: CommentId, comment: Comment) {
        self.doc.comments.insert(id, Arc::new(comment));
    }

    /// Pictures of the package that nothing has asked for yet are kept too.
    fn media(&mut self) -> Result<()> {
        for (path, bytes) in &self.files.files {
            if path.starts_with("Pictures/") {
                drawing::add_media(&mut self.doc.media, path, bytes);
            }
        }
        Ok(())
    }

    /// Counts characters a file generates from a few bytes.
    fn repeat(&mut self, count: usize) -> Result<()> {
        self.repeated = self.repeated.saturating_add(count);
        if self.repeated > MAX_REPEATED { Err(Error::TooLarge("too much repeated content".into())) } else { Ok(()) }
    }

    fn list_id(&mut self, style: &str) -> ListId {
        self.lists.by_name.get(style).copied().unwrap_or(ListId(0))
    }

    fn sections(&mut self, mut builder: page::Builder, blocks: Vec<Arc<Block>>) -> Result<()> {
        builder.cut(blocks);
        let mut previous = page::Shown::default();
        let mut out: Vec<Section> = Vec::new();
        if builder.drafts.len() > MAX_SECTIONS {
            return Err(Error::TooLarge("too many sections".into()));
        }
        for draft in builder.drafts {
            let section = self.build_section(draft, &mut previous)?;
            out.push(section)
        }
        if out.is_empty() {
            out.push(Section::default())
        }
        self.doc.sections = out;
        Ok(())
    }
}

/// Widest text line used when nothing tells the size of the page.
pub const DEFAULT_WIDTH: Length = Length(5_760_000);

pub type Lists = BTreeMap<ListId, rt_document::ListDef>;
