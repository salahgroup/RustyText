//! Where bookmarks and comments begin and end across the whole document.

use rt_core::NodeId;
use rt_document::{Block, CommentId, Document, DrawingKind, Inline, MarkKind, Paragraph};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(super) enum Key {
    Bookmark(String),
    Comment(CommentId),
}

pub(super) fn key(kind: &MarkKind) -> Option<Key> {
    match kind {
        MarkKind::Bookmark { name } => Some(Key::Bookmark(name.clone())),
        MarkKind::Comment(id) => Some(Key::Comment(*id)),
        _ => None,
    }
}

/// First and last paragraph of every range.
#[derive(Default)]
pub(super) struct Ranges(HashMap<Key, (NodeId, NodeId)>);

impl Ranges {
    pub fn starts_in(&self, key: &Key, paragraph: NodeId) -> bool {
        self.0.get(key).is_none_or(|r| r.0 == paragraph)
    }

    pub fn ends_in(&self, key: &Key, paragraph: NodeId) -> bool {
        self.0.get(key).is_none_or(|r| r.1 == paragraph)
    }

    pub fn has(&self, key: &Key) -> bool {
        self.0.contains_key(key)
    }

    /// Makes `copy` begin and end where `original` does.
    pub fn alias(&mut self, copy: Key, original: &Key) {
        if let Some(range) = self.0.get(original).copied() {
            self.0.insert(copy, range);
        }
    }

    fn paragraph(&mut self, p: &Paragraph) {
        for mark in &p.marks {
            if let Some(key) = key(&mark.kind) {
                self.0.entry(key).or_insert((p.id, p.id)).1 = p.id;
            }
        }
        for inline in &p.inlines {
            if let Inline::Drawing(d) = inline {
                self.drawing(&d.kind);
            }
        }
    }

    fn drawing(&mut self, kind: &DrawingKind) {
        match kind {
            DrawingKind::Shape(s) => self.blocks(&s.blocks),
            DrawingKind::TextFrame { blocks, .. } => self.blocks(blocks),
            DrawingKind::Group(children) => children.iter().for_each(|c| self.drawing(&c.1.kind)),
            DrawingKind::Image { .. } => {}
        }
    }

    fn blocks(&mut self, blocks: &[Arc<Block>]) {
        for block in blocks {
            match &**block {
                Block::Paragraph(p) => self.paragraph(p),
                Block::Table(t) => t.rows.iter().flat_map(|r| &r.cells).for_each(|c| self.blocks(&c.blocks)),
            }
        }
    }

    pub fn of(document: &Document) -> Self {
        let mut out = Self::default();
        for section in &document.sections {
            out.blocks(&section.blocks);
            for set in [&section.page.header, &section.page.footer] {
                [&set.default, &set.first, &set.even].into_iter().flatten().for_each(|b| out.blocks(b));
            }
        }
        document.notes.values().for_each(|n| out.blocks(&n.blocks));
        out
    }
}

/// Largest identifier written in a kept fragment, so that new ones can start above it.
pub(super) fn largest_kept_id(document: &Document) -> u32 {
    fn of(blocks: &[Arc<Block>], largest: &mut u32) {
        for block in blocks {
            match &**block {
                Block::Table(t) => t.rows.iter().flat_map(|r| &r.cells).for_each(|c| of(&c.blocks, largest)),
                Block::Paragraph(p) => {
                    for inline in &p.inlines {
                        let Inline::Unknown { xml, .. } = inline else { continue };
                        for after in xml.split("w:id=\"").skip(1).chain(xml.split("docPr id=\"").skip(1)) {
                            let number = after.split('"').next().and_then(|n| n.parse::<u32>().ok());
                            *largest = number.filter(|n| *n < 1 << 30).map_or(*largest, |n| n.max(*largest));
                        }
                    }
                }
            }
        }
    }
    let mut largest = 0;
    for section in &document.sections {
        of(&section.blocks, &mut largest);
        for set in [&section.page.header, &section.page.footer] {
            [&set.default, &set.first, &set.even].into_iter().flatten().for_each(|b| of(b, &mut largest));
        }
    }
    document.notes.values().for_each(|n| of(&n.blocks, &mut largest));
    document.comments.values().for_each(|c| of(&c.blocks, &mut largest));
    largest
}
