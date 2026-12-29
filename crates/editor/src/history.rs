//! Every change to the document goes through [`Tx`], which keeps what is needed to take it back.

use crate::access::{self, Blocks, MAX_DEPTH};
use rt_document::{
    Block, Comment, CommentId, Document, Inline, ListDef, ListId, Media, MediaId, Metadata, Note, NoteId, Paragraph, Position, Range,
    Section, Settings, Step, Story, StyleSheet,
};
use std::collections::BTreeMap;
use std::sync::Arc;

/// One reversible change: applying it gives back the change that undoes it.
pub(crate) enum Change {
    /// Puts `old` back in place of `count` blocks of a story; `section` counts for the body only.
    Splice {
        story: Story,
        section: usize,
        at: usize,
        count: usize,
        old: Blocks,
    },
    Sections(Vec<Section>),
    Note(NoteId, Option<Arc<Note>>),
    Comment(CommentId, Option<Arc<Comment>>),
    Media(MediaId, Option<Arc<Media>>),
    Styles(Arc<StyleSheet>),
    Lists(Arc<BTreeMap<ListId, ListDef>>),
    Settings(Box<Settings>),
    Metadata(Box<Metadata>),
}

fn swap_entry<K: Ord + Clone, V>(map: &mut BTreeMap<K, V>, key: K, value: Option<V>) -> Option<V> {
    match value {
        Some(v) => map.insert(key, v),
        None => map.remove(&key),
    }
}

/// Mutable top list of a story held outside the body.
fn story_list_mut(doc: &mut Document, story: Story) -> Option<&mut Blocks> {
    match story {
        Story::Body => None,
        Story::Header { section, variant } => header_mut(&mut doc.sections.get_mut(section)?.page.header, variant),
        Story::Footer { section, variant } => header_mut(&mut doc.sections.get_mut(section)?.page.footer, variant),
        Story::Note(id) => doc.notes.get_mut(&id).map(|n| &mut Arc::make_mut(n).blocks),
        Story::Comment(id) => doc.comments.get_mut(&id).map(|c| &mut Arc::make_mut(c).blocks),
        Story::Frame(_) => None,
    }
}

fn header_mut(h: &mut rt_document::HeaderFooter, variant: rt_document::HeaderVariant) -> Option<&mut Blocks> {
    use rt_document::HeaderVariant as V;
    match variant {
        V::Default => h.default.as_mut(),
        V::First => h.first.as_mut(),
        V::Even => h.even.as_mut(),
    }
}

/// The list `splice` changes: a section for the body, else the story's top list.
fn top_list(doc: &mut Document, story: Story, section: usize) -> Option<&mut Blocks> {
    match story {
        Story::Body => doc.sections.get_mut(section).map(|s| &mut s.blocks),
        _ => story_list_mut(doc, story),
    }
}

fn replace(list: &mut Blocks, at: usize, count: usize, new: Blocks) -> Blocks {
    let at = at.min(list.len());
    let end = at.saturating_add(count).min(list.len());
    list.splice(at..end, new).collect()
}

impl Change {
    pub(crate) fn apply(self, doc: &mut Document) -> Option<Self> {
        Some(match self {
            Self::Splice { story, section, at, count, old } => {
                let new_count = old.len();
                let removed = replace(top_list(doc, story, section)?, at, count, old);
                Self::Splice { story, section, at, count: new_count, old: removed }
            }
            Self::Sections(s) => Self::Sections(std::mem::replace(&mut doc.sections, s)),
            Self::Note(id, v) => Self::Note(id, swap_entry(&mut doc.notes, id, v)),
            Self::Comment(id, v) => Self::Comment(id, swap_entry(&mut doc.comments, id, v)),
            Self::Media(id, v) => Self::Media(id.clone(), swap_entry(&mut doc.media, id, v)),
            Self::Styles(s) => Self::Styles(std::mem::replace(&mut doc.styles, s)),
            Self::Lists(l) => Self::Lists(std::mem::replace(&mut doc.lists, l)),
            Self::Settings(s) => Self::Settings(Box::new(std::mem::replace(&mut doc.settings, *s))),
            Self::Metadata(m) => Self::Metadata(Box::new(std::mem::replace(&mut doc.meta, *m))),
        })
    }

    /// Whether the change left the document as it was.
    pub(crate) fn is_noop(&self, doc: &Document) -> bool {
        match self {
            Self::Splice { story, section, at, count, old } => {
                let list = match story {
                    Story::Body => doc.sections.get(*section).map(|s| &s.blocks),
                    _ => access::story_list(doc, *story),
                };
                list.and_then(|l| l.get(*at..at.checked_add(*count)?)).is_some_and(|new| new == old.as_slice())
            }
            Self::Sections(s) => *s == doc.sections,
            Self::Note(id, v) => doc.notes.get(id) == v.as_ref(),
            Self::Comment(id, v) => doc.comments.get(id) == v.as_ref(),
            Self::Media(id, v) => doc.media.get(id) == v.as_ref(),
            Self::Styles(s) => *s == doc.styles,
            Self::Lists(l) => *l == doc.lists,
            Self::Settings(s) => **s == doc.settings,
            Self::Metadata(m) => **m == doc.meta,
        }
    }
}

/// A block of the top of a story that the current typing group has already saved.
pub(crate) type Saved = (Story, usize, usize);

/// A set of changes being made.
pub(crate) struct Tx<'a> {
    pub doc: &'a mut Document,
    pub changes: Vec<Change>,
    /// Block that needs no new copy because undo already holds its older state.
    pub saved: Option<Saved>,
}

impl<'a> Tx<'a> {
    pub(crate) fn new(doc: &'a mut Document) -> Self {
        Self { doc, changes: Vec::new(), saved: None }
    }

    /// Section and index of a top block; the end of the story belongs to the last section.
    pub(crate) fn place(&self, story: Story, at: usize) -> (usize, usize) {
        if story != Story::Body {
            return (0, at);
        }
        self.doc.locate(at).unwrap_or_else(|| {
            let last = self.doc.sections.len().saturating_sub(1);
            (last, self.doc.sections.last().map_or(0, |s| s.blocks.len()))
        })
    }

    /// Replaces `remove` blocks at `at` in the list at `prefix`. In the body the removed blocks stay in one section.
    pub(crate) fn splice(&mut self, story: Story, prefix: &[Step], at: usize, remove: usize, insert: Blocks) {
        if let Some((Step::Cell { row, cell }, table)) = prefix.split_last() {
            if let Some(Block::Table(t)) = self.block_mut(story, table)
                && let Some(c) = t.rows.get_mut(*row).and_then(|r| r.cells.get_mut(*cell))
            {
                replace(&mut c.blocks, at, remove, insert);
            }
        } else if let Story::Frame(id) = story {
            if let Some(list) = self.frame_mut(id) {
                replace(list, at, remove, insert);
            }
        } else {
            let (section, at) = self.place(story, at);
            let count = insert.len();
            if let Some(list) = top_list(self.doc, story, section) {
                let old = replace(list, at, remove, insert);
                self.changes.push(Change::Splice { story, section, at, count, old });
            }
        }
    }

    fn frame_mut(&mut self, id: rt_core::NodeId) -> Option<&mut Blocks> {
        let (host, index) = access::find_drawing(self.doc, id)?;
        match self.para_mut(&host)?.inlines.get_mut(index)? {
            Inline::Drawing(d) => access::frame_blocks_mut(d, id, 0),
            _ => None,
        }
    }

    /// Whether the last change already holds the older state of this block.
    fn just_saved(&self, key: Saved) -> bool {
        matches!(self.changes.last(), Some(Change::Splice { story, section, at, count: 1, old })
            if old.len() == 1 && (*story, *section, *at) == key)
    }

    /// Block at `path`, after saving the top block that holds it.
    pub(crate) fn block_mut(&mut self, story: Story, path: &[Step]) -> Option<&mut Block> {
        let (Step::Block(first), rest) = path.split_first()? else { return None };
        if rest.len() > 2 * MAX_DEPTH || access::block(self.doc, story, path).is_none() {
            return None;
        }
        let top = match story {
            Story::Frame(id) => self.frame_mut(id)?.get_mut(*first)?,
            _ => {
                let (section, at) = self.place(story, *first);
                if self.saved != Some((story, section, at)) && !self.just_saved((story, section, at)) {
                    let old = match story {
                        Story::Body => self.doc.sections.get(section)?.blocks.get(at)?,
                        _ => access::story_list(self.doc, story)?.get(at)?,
                    };
                    self.changes.push(Change::Splice { story, section, at, count: 1, old: vec![old.clone()] });
                }
                top_list(self.doc, story, section)?.get_mut(at)?
            }
        };
        let mut block = Arc::make_mut(top);
        let mut rest = rest;
        while let [Step::Cell { row, cell }, Step::Block(i), tail @ ..] = rest {
            let Block::Table(t) = block else { return None };
            block = Arc::make_mut(t.rows.get_mut(*row)?.cells.get_mut(*cell)?.blocks.get_mut(*i)?);
            rest = tail;
        }
        Some(block)
    }

    pub(crate) fn para_mut(&mut self, at: &Position) -> Option<&mut Paragraph> {
        match self.block_mut(at.story, &at.path)? {
            Block::Paragraph(p) => Some(p),
            Block::Table(_) => None,
        }
    }

    pub(crate) fn sections(&mut self, sections: Vec<Section>) {
        self.changes.push(Change::Sections(std::mem::replace(&mut self.doc.sections, sections)));
    }

    fn record(&mut self, change: Change) {
        if let Some(inverse) = change.apply(self.doc) {
            self.changes.push(inverse);
        }
    }

    pub(crate) fn note(&mut self, id: NoteId, note: Option<Note>) {
        self.record(Change::Note(id, note.map(Arc::new)));
    }

    pub(crate) fn comment(&mut self, id: CommentId, comment: Option<Comment>) {
        self.record(Change::Comment(id, comment.map(Arc::new)));
    }

    pub(crate) fn media(&mut self, id: MediaId, media: Arc<Media>) {
        self.record(Change::Media(id, Some(media)));
    }

    pub(crate) fn styles(&mut self, styles: StyleSheet) {
        self.record(Change::Styles(Arc::new(styles)));
    }

    pub(crate) fn lists(&mut self, lists: BTreeMap<ListId, ListDef>) {
        self.record(Change::Lists(Arc::new(lists)));
    }

    pub(crate) fn settings(&mut self, settings: Settings) {
        self.record(Change::Settings(Box::new(settings)));
    }

    pub(crate) fn metadata(&mut self, meta: Metadata) {
        self.record(Change::Metadata(Box::new(meta)));
    }
}

/// One entry of the undo list.
pub(crate) struct Entry {
    pub changes: Vec<Change>,
    pub before: Range,
    pub after: Range,
    pub typing: Option<Saved>,
}

/// Undoes changes in reverse order and returns what redoes them.
pub(crate) fn revert(doc: &mut Document, changes: Vec<Change>) -> Vec<Change> {
    changes.into_iter().rev().filter_map(|c| c.apply(doc)).collect()
}
