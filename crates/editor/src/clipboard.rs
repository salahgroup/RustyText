//! Copy, cut, paste and drag and drop. A fragment is a [`Document`] of its own.

use crate::access::{self, MAX_DEPTH};
use crate::delete::Refs;
use crate::para;
use crate::select::{self, Span};
use crate::table_cells::fix_merges;
use crate::{Command, Editor, Op};
use rt_core::NodeId;
use rt_document::{
    Block, CommentId, Document, Drawing, DrawingKind, Inline, ListId, Mark, MarkKind, MediaId, NoteId, Paragraph, Position, Range, Step,
    Story, Table,
};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

/// Deepest table nesting a paste may create.
const MAX_TABLE_NESTING: usize = 16;
/// Name of the bookmark that follows a drop target while the selection is removed.
const DROP: &str = "\u{1}drop";

fn table_depth(blocks: &[Arc<Block>], level: usize) -> usize {
    let depth = |b: &Arc<Block>| match &**b {
        Block::Table(t) if level < MAX_DEPTH => {
            1 + t.rows.iter().flat_map(|r| &r.cells).map(|c| table_depth(&c.blocks, level + 1)).max().unwrap_or(0)
        }
        _ => 0,
    };
    blocks.iter().map(depth).max().unwrap_or(0)
}

/// The selected part of the document.
fn fragment_blocks(doc: &Document, span: &Span) -> Vec<Arc<Block>> {
    match span {
        Span::Text { story, prefix, from, to } => (from.block..=to.block)
            .filter_map(|i| {
                let mut path = prefix.clone();
                path.push(Step::Block(i));
                let block = access::block(doc, *story, &path)?;
                Some(match &**block {
                    Block::Paragraph(p) => {
                        let start = from.offset.filter(|_| i == from.block).unwrap_or(0);
                        let end = to.offset.filter(|_| i == to.block).unwrap_or(p.text.len());
                        Arc::new(Block::Paragraph(para::slice(p, start..end)))
                    }
                    Block::Table(_) => block.clone(),
                })
            })
            .collect(),
        Span::Cells { story, table, rows, columns } => {
            let Some(t) = access::table(doc, *story, table) else { return Vec::new() };
            vec![Arc::new(Block::Table(sub_table(t, *rows, *columns))), Arc::new(Block::Paragraph(Paragraph::default()))]
        }
    }
}

fn sub_table(t: &Table, rows: (usize, usize), columns: (usize, usize)) -> Table {
    let mut out = t.clone();
    out.id = NodeId::new();
    out.grid = t.grid.iter().take(columns.1).skip(columns.0).copied().collect();
    out.rows.truncate(rows.1);
    out.rows.drain(..rows.0.min(out.rows.len()));
    for row in &mut out.rows {
        let mut at = 0;
        row.cells.retain_mut(|c| {
            let (start, end) = (at, at + usize::from(c.span));
            at = end;
            let kept = end.min(columns.1).saturating_sub(start.max(columns.0));
            c.span = kept as u16;
            kept > 0
        });
    }
    fix_merges(&mut out);
    out
}

fn drawing_media(blocks: &[Arc<Block>], out: &mut BTreeSet<MediaId>) {
    fn of(d: &Drawing, out: &mut BTreeSet<MediaId>, depth: usize) {
        match &d.kind {
            DrawingKind::Image { media, .. } => {
                out.insert(media.clone());
            }
            DrawingKind::Group(c) if depth < MAX_DEPTH => c.iter().for_each(|(_, d)| of(d, out, depth + 1)),
            _ => {
                let mut lists = Vec::new();
                access::drawing_lists(d, 0, &mut lists);
                lists.iter().for_each(|(_, l)| drawing_media(l, out));
            }
        }
    }
    access::walk(blocks, &mut Vec::new(), 0, &mut |_, p| {
        for inline in &p.inlines {
            if let Inline::Drawing(d) = inline {
                of(d, out, 0);
            }
        }
    });
}

/// Builds the fragment for a span, with everything its content refers to.
fn extract(doc: &Document, span: &Span) -> Document {
    let mut blocks = fragment_blocks(doc, span);
    let mut out = Document::new();
    out.styles = doc.styles.clone();
    out.lists = doc.lists.clone();
    out.settings.language = doc.settings.language.clone();
    let mut refs = Refs::of(&blocks);
    for id in refs.notes.clone() {
        if let Some(note) = doc.notes.get(&id) {
            refs.add_blocks(&note.blocks, 0);
            out.notes.insert(id, note.clone());
        }
    }
    let mut media = BTreeSet::new();
    drawing_media(&blocks, &mut media);
    out.notes.values().for_each(|n| drawing_media(&n.blocks, &mut media));
    for id in &refs.comments {
        if let Some(comment) = doc.comments.get(id) {
            drawing_media(&comment.blocks, &mut media);
            out.comments.insert(*id, comment.clone());
        }
    }
    out.media = media.into_iter().filter_map(|id| Some((id.clone(), doc.media.get(&id)?.clone()))).collect();
    if !matches!(blocks.last().map(|b| &**b), Some(Block::Paragraph(_))) {
        blocks.push(Arc::new(Block::Paragraph(Paragraph::default())));
    }
    if let Some(s) = out.sections.first_mut() {
        s.blocks = blocks;
    }
    out
}

/// Renames everything in pasted content so that it cannot clash with the document.
#[derive(Default)]
struct Import {
    notes: BTreeMap<NoteId, NoteId>,
    comments: BTreeMap<CommentId, CommentId>,
    lists: BTreeMap<ListId, ListId>,
    media: BTreeMap<MediaId, MediaId>,
    bookmarks: HashSet<String>,
}

impl Import {
    fn blocks(&mut self, blocks: &mut [Arc<Block>], depth: usize) {
        for block in blocks {
            match Arc::make_mut(block) {
                Block::Paragraph(p) => self.paragraph(p, depth),
                Block::Table(t) => {
                    t.id = NodeId::new();
                    for cell in t.rows.iter_mut().flat_map(|r| &mut r.cells) {
                        cell.id = NodeId::new();
                        if depth < MAX_DEPTH {
                            self.blocks(&mut cell.blocks, depth + 1);
                        }
                    }
                }
            }
        }
    }

    fn paragraph(&mut self, p: &mut Paragraph, depth: usize) {
        p.id = NodeId::new();
        if let Some(l) = &mut p.list {
            l.level = l.level.min(8);
            l.list = self.lists.get(&l.list).copied().unwrap_or(ListId(0));
        }
        // Notes that cannot come along take their reference mark with them.
        let mut at = 0;
        while let Some(found) = p.text.get(at..).and_then(|t| t.find(rt_document::OBJECT)).map(|i| at + i) {
            at = found + rt_document::OBJECT.len_utf8();
            let lost = p.inline_index(found).and_then(|i| p.inlines.get(i)).is_some_and(|i| match i {
                Inline::Note(id) => !self.notes.contains_key(id),
                _ => false,
            });
            if lost {
                para::delete(p, found..at);
                at = found;
            }
        }
        for inline in &mut p.inlines {
            match inline {
                // Each note can be referred to once.
                Inline::Note(id) => *id = self.notes.get(id).copied().unwrap_or(*id),
                Inline::Drawing(d) => self.drawing(d, depth),
                _ => {}
            }
        }
        let marks = std::mem::take(&mut p.marks);
        p.marks = marks.into_iter().filter_map(|m| self.mark(m)).collect();
        p.normalize();
    }

    fn mark(&mut self, mut mark: Mark) -> Option<Mark> {
        match &mut mark.kind {
            MarkKind::Comment(id) => *id = *self.comments.get(id)?,
            MarkKind::Bookmark { name } if self.bookmarks.contains(name) => return None,
            _ => {}
        }
        Some(mark)
    }

    fn drawing(&mut self, d: &mut Drawing, depth: usize) {
        d.id = NodeId::new();
        match &mut d.kind {
            DrawingKind::Image { media, .. } => {
                if let Some(new) = self.media.get(media) {
                    *media = new.clone();
                }
            }
            DrawingKind::TextFrame { blocks, .. } if depth < MAX_DEPTH => self.blocks(blocks, depth + 1),
            DrawingKind::Shape(s) if depth < MAX_DEPTH => self.blocks(&mut s.blocks, depth + 1),
            DrawingKind::Group(c) if depth < MAX_DEPTH => c.iter_mut().for_each(|(_, d)| self.drawing(d, depth + 1)),
            _ => {}
        }
    }
}

impl Op<'_> {
    /// Gives copied blocks new ids and drops what cannot be shared: note references and comment marks.
    pub(crate) fn renew_blocks(&mut self, blocks: &mut [Arc<Block>]) {
        let lists = self.tx.doc.lists.keys().map(|id| (*id, *id)).collect();
        Import { lists, ..Import::default() }.blocks(blocks, 0);
    }

    /// Gives a drawing new ids, its text included.
    pub(crate) fn renew_drawing(&mut self, d: &mut Drawing) {
        let lists = self.tx.doc.lists.keys().map(|id| (*id, *id)).collect();
        Import { lists, ..Import::default() }.drawing(d, 0);
    }

    fn import_styles_and_lists(&mut self, from: &Document, import: &mut Import) {
        if from.styles.styles.keys().any(|id| !self.tx.doc.styles.styles.contains_key(id)) {
            let mut styles = (*self.tx.doc.styles).clone();
            for (id, style) in &from.styles.styles {
                styles.styles.entry(id.clone()).or_insert_with(|| style.clone());
            }
            self.tx.styles(styles);
        }
        let mut lists = (*self.tx.doc.lists).clone();
        for (id, def) in from.lists.iter().filter(|(id, _)| id.0 != 0) {
            let new = match lists.get(id) {
                Some(mine) if mine == def => *id,
                None => *id,
                Some(_) => lists.iter().find(|(_, d)| *d == def).map_or_else(|| crate::lists::free_id(&lists), |(id, _)| *id),
            };
            lists.insert(new, def.clone());
            import.lists.insert(*id, new);
        }
        if lists != *self.tx.doc.lists {
            self.tx.lists(lists);
        }
    }

    fn import_media(&mut self, from: &Document, import: &mut Import) {
        for (id, media) in &from.media {
            let mut new = id.clone();
            let mut n = 1;
            while self.tx.doc.media.get(&new).is_some_and(|m| m != media) {
                n += 1;
                new = MediaId(format!("{n}-{}", id.0));
            }
            if !self.tx.doc.media.contains_key(&new) {
                self.tx.media(new.clone(), media.clone());
            }
            import.media.insert(id.clone(), new);
        }
    }

    /// Brings in what the fragment needs and returns its blocks, renamed for the story they go to.
    fn import(&mut self, from: &Document, story: Story) -> Vec<Arc<Block>> {
        let mut blocks: Vec<Arc<Block>> = from.sections.iter().flat_map(|s| s.blocks.iter().cloned()).collect();
        let mut import = Import::default();
        self.import_styles_and_lists(from, &mut import);
        self.import_media(from, &mut import);
        for (_, p) in access::all_paragraphs(self.tx.doc) {
            import.bookmarks.extend(p.marks.iter().filter_map(|m| match &m.kind {
                MarkKind::Bookmark { name } => Some(name.clone()),
                _ => None,
            }));
        }
        let mut next_note = self.tx.doc.notes.keys().next_back().map_or(1, |id| id.0.saturating_add(1));
        let mut next_comment = self.tx.doc.comments.keys().next_back().map_or(1, |id| id.0.saturating_add(1));
        // Notes live in the body and in frames; a note cannot hold another.
        if access::in_body(self.tx.doc, story) {
            for id in from.notes.keys() {
                import.notes.insert(*id, NoteId(next_note));
                next_note = next_note.saturating_add(1);
            }
        }
        if !matches!(story, Story::Comment(_)) {
            for id in from.comments.keys() {
                import.comments.insert(*id, CommentId(next_comment));
                next_comment = next_comment.saturating_add(1);
            }
        }
        import.blocks(&mut blocks, 0);
        // Only the notes the blocks refer to, and each only once.
        let mut used = BTreeSet::new();
        dedupe_notes(&mut blocks, &mut used, 0);
        // References held by frames count too.
        used.extend(Refs::of(&blocks).notes);
        let mut referred = Refs::of(&blocks);
        for (old, new) in import.notes.clone() {
            if let Some(note) = from.notes.get(&old).filter(|_| used.contains(&new)) {
                let mut note = (**note).clone();
                let mut inner = Import { notes: BTreeMap::new(), ..Import::default() };
                inner.lists = import.lists.clone();
                inner.media = import.media.clone();
                inner.comments = import.comments.clone();
                inner.blocks(&mut note.blocks, 0);
                referred.add_blocks(&note.blocks, 0);
                self.tx.note(new, Some(note));
            }
        }
        for (old, new) in &import.comments {
            if let Some(comment) = from.comments.get(old) {
                let replies_to = comment.parent.and_then(|p| import.comments.get(&p).copied());
                if referred.comments.contains(new) || replies_to.is_some_and(|p| referred.comments.contains(&p)) {
                    let mut comment = (**comment).clone();
                    comment.parent = replies_to;
                    let mut inner = Import { lists: import.lists.clone(), media: import.media.clone(), ..Import::default() };
                    inner.blocks(&mut comment.blocks, 0);
                    self.tx.comment(*new, Some(comment));
                }
            }
        }
        blocks
    }

    pub(crate) fn paste(&mut self, from: &Document) {
        self.erase_selection();
        self.sel = Range::caret(self.sel.head.clone());
        let at = self.sel.head.clone();
        let nesting = at.path.iter().filter(|s| matches!(s, Step::Cell { .. })).count();
        let incoming: Vec<Arc<Block>> = from.sections.iter().flat_map(|s| s.blocks.iter().cloned()).collect();
        if incoming.is_empty() || nesting + table_depth(&incoming, 0) > MAX_TABLE_NESTING {
            return;
        }
        let blocks = self.import(from, at.story);
        self.insert_blocks(blocks);
    }

    /// Splices blocks in at the caret, joining the outer paragraphs with the text around it.
    pub(crate) fn insert_blocks(&mut self, mut blocks: Vec<Arc<Block>>) {
        let at = self.sel.head.clone();
        let Some(target) = self.current().cloned() else { return };
        let Some((Step::Block(index), prefix)) = at.path.split_last() else { return };
        if self.tx.doc.settings.track_changes {
            crate::revisions::mark_blocks(&mut blocks, &self.insertion(), 0);
        }
        let mut head = target.clone();
        let tail = para::split(&mut head, at.offset);
        let single = blocks.len() == 1 && blocks[0].as_paragraph().is_some();
        let mut end = 0;
        // The last paragraph takes the text that followed the caret.
        if let Some(Block::Paragraph(last)) = blocks.last().map(|b| &**b) {
            let mut joined = last.clone();
            end = joined.text.len();
            if joined.text.is_empty() && !single {
                joined = tail.clone();
                joined.id = NodeId::new();
            } else {
                para::append(&mut joined, &tail);
            }
            if let Some(b) = blocks.last_mut() {
                *b = Arc::new(Block::Paragraph(joined));
            }
        }
        // The first paragraph goes on from the text before the caret.
        match blocks.first().map(|b| &**b) {
            Some(Block::Paragraph(first)) => {
                let mut joined = head.clone();
                if head.text.is_empty() {
                    joined.style = first.style.clone();
                    joined.props = first.props.clone();
                    joined.list = first.list;
                    joined.mark = first.mark.clone();
                }
                para::append(&mut joined, first);
                if single {
                    end += head.text.len();
                }
                blocks[0] = Arc::new(Block::Paragraph(joined));
            }
            _ if !head.text.is_empty() => blocks.insert(0, Arc::new(Block::Paragraph(head))),
            _ => {}
        }
        let count = blocks.len();
        self.replace_blocks(at.story, prefix, *index, *index, blocks);
        self.caret_at(at.story, prefix, index + count - 1, end);
    }

    pub(crate) fn move_selection(&mut self, to: &Position, copy: bool) {
        let to = crate::nav::sanitize(self.tx.doc, to);
        let range = self.sel.clone();
        let (start, end) = range.ordered();
        let inside = to.compare(start).is_some_and(|o| o.is_ge()) && to.compare(end).is_some_and(|o| o.is_le());
        if range.is_caret() || (inside && !copy) {
            return;
        }
        let span = select::span(self.tx.doc, &range);
        let fragment = extract(self.tx.doc, &span);
        let Some(p) = self.tx.para_mut(&to) else { return };
        p.marks.push(Mark { range: to.offset..to.offset, kind: MarkKind::Bookmark { name: DROP.into() } });
        if !copy {
            self.erase_selection();
        }
        let is_drop = |k: &MarkKind| matches!(k, MarkKind::Bookmark { name } if name == DROP);
        let found = access::all_paragraphs(self.tx.doc).into_iter().find_map(|(mut at, p)| {
            at.offset = p.marks.iter().find(|m| is_drop(&m.kind))?.range.start;
            Some(at)
        });
        let Some(found) = found else { return };
        if let Some(p) = self.tx.para_mut(&found) {
            p.marks.retain(|m| !is_drop(&m.kind));
        }
        self.sel = Range::caret(found);
        self.paste(&fragment);
    }
}

/// Removes the second and later references to a note.
fn dedupe_notes(blocks: &mut [Arc<Block>], used: &mut BTreeSet<NoteId>, depth: usize) {
    for block in blocks {
        match Arc::make_mut(block) {
            Block::Paragraph(p) => {
                let mut at = 0;
                while let Some(found) = p.text.get(at..).and_then(|t| t.find(rt_document::OBJECT)).map(|i| at + i) {
                    at = found + rt_document::OBJECT.len_utf8();
                    if let Some(Inline::Note(id)) = p.inline_index(found).and_then(|i| p.inlines.get(i))
                        && !used.insert(*id)
                    {
                        para::delete(p, found..at);
                        at = found;
                    }
                }
            }
            Block::Table(t) if depth < MAX_DEPTH => {
                t.rows.iter_mut().flat_map(|r| &mut r.cells).for_each(|c| dedupe_notes(&mut c.blocks, used, depth + 1));
            }
            Block::Table(_) => {}
        }
    }
}

impl Editor {
    /// The selection as a document of its own; `None` for a caret.
    pub fn copy(&self) -> Option<Document> {
        let at = |p| crate::nav::sanitize(&self.document, p);
        let range = Range { anchor: at(&self.selection.anchor), head: at(&self.selection.head) };
        (!range.is_caret()).then(|| extract(&self.document, &select::span(&self.document, &range)))
    }

    /// Copies the selection, then removes it.
    pub fn cut(&mut self) -> Option<Document> {
        let fragment = self.copy()?;
        self.run(Command::Delete);
        Some(fragment)
    }
}
