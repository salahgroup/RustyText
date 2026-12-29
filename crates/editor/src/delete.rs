//! Removing a selection, and the notes and comments that go with it.

use crate::Op;
use crate::access::{self, MAX_DEPTH};
use crate::para;
use crate::select::{self, End, Span};
use rt_document::{Block, CommentId, Inline, MarkKind, NoteId, Paragraph, Position, Range, Section, Step, Story};
use std::collections::BTreeSet;
use std::sync::Arc;

/// Notes and comments referred to by some content.
#[derive(Default)]
pub(crate) struct Refs {
    pub notes: BTreeSet<NoteId>,
    pub comments: BTreeSet<CommentId>,
}

impl Refs {
    pub(crate) fn add_blocks(&mut self, blocks: &[Arc<Block>], depth: usize) {
        for block in blocks {
            match &**block {
                Block::Paragraph(p) => self.add_paragraph(p, depth),
                Block::Table(t) if depth < MAX_DEPTH => {
                    t.rows.iter().flat_map(|r| &r.cells).for_each(|c| self.add_blocks(&c.blocks, depth + 1));
                }
                Block::Table(_) => {}
            }
        }
    }

    pub(crate) fn add_paragraph(&mut self, p: &Paragraph, depth: usize) {
        self.comments.extend(p.marks.iter().filter_map(|m| match m.kind {
            MarkKind::Comment(id) => Some(id),
            _ => None,
        }));
        for inline in &p.inlines {
            match inline {
                Inline::Note(id) => {
                    self.notes.insert(*id);
                }
                Inline::Drawing(d) if depth < MAX_DEPTH => {
                    let mut lists = Vec::new();
                    access::drawing_lists(d, 0, &mut lists);
                    lists.iter().for_each(|(_, l)| self.add_blocks(l, depth + 1));
                }
                _ => {}
            }
        }
    }

    pub(crate) fn of(blocks: &[Arc<Block>]) -> Self {
        let mut refs = Self::default();
        refs.add_blocks(blocks, 0);
        refs
    }
}

impl Op<'_> {
    /// Removes the notes and comments that `before` referred to and `after` no longer does.
    pub(crate) fn drop_orphans(&mut self, before: &Refs, after: &Refs) {
        let mut comments: BTreeSet<CommentId> = before.comments.difference(&after.comments).copied().collect();
        let mut notes: Vec<NoteId> = before.notes.difference(&after.notes).copied().collect();
        // What a removed note referred to goes with it.
        while let Some(id) = notes.pop() {
            if let Some(note) = self.tx.doc.notes.get(&id) {
                let inner = Refs::of(&note.blocks);
                comments.extend(inner.comments);
                notes.extend(inner.notes);
                self.tx.note(id, None);
            }
        }
        if comments.is_empty() {
            return;
        }
        for (_, p) in access::all_paragraphs(self.tx.doc) {
            for mark in &p.marks {
                if let MarkKind::Comment(id) = mark.kind {
                    comments.remove(&id);
                }
            }
        }
        for id in comments {
            self.remove_comment(id);
        }
    }

    /// Removes a comment and its replies.
    pub(crate) fn remove_comment(&mut self, id: CommentId) {
        let mut queue = vec![id];
        while let Some(id) = queue.pop() {
            if self.tx.doc.comments.contains_key(&id) {
                self.tx.comment(id, None);
                queue.extend(self.tx.doc.comments.iter().filter(|(_, c)| c.parent == Some(id)).map(|(id, _)| *id));
            }
        }
    }

    /// Puts the caret at the nearest place to a block of a list.
    pub(crate) fn caret_at(&mut self, story: Story, prefix: &[Step], block: usize, offset: usize) {
        let mut path = prefix.to_vec();
        path.push(Step::Block(block));
        self.sel = Range::caret(crate::nav::sanitize(self.tx.doc, &Position { story, path, offset }));
    }

    /// Removes what is selected and leaves a caret there; nothing for a caret.
    pub(crate) fn delete_selection(&mut self) {
        if self.sel.is_caret() {
            return;
        }
        match select::span(self.tx.doc, &self.sel) {
            Span::Text { story, prefix, from, to } => self.delete_stretch(story, &prefix, from, to),
            span @ Span::Cells { .. } => self.clear_cells(&span),
        }
    }

    /// Empties the selected cells, keeping the cells themselves.
    fn clear_cells(&mut self, span: &Span) {
        let Span::Cells { story, table, rows, columns } = span else { return };
        let Some(t) = access::table(self.tx.doc, *story, table) else { return };
        let cells = select::cells_in(t, *rows, *columns);
        let mut before = Refs::default();
        cells.iter().filter_map(|&(r, c)| t.rows.get(r)?.cells.get(c)).for_each(|c| before.add_blocks(&c.blocks, 0));
        if let Some(Block::Table(t)) = self.tx.block_mut(*story, table) {
            for &(r, c) in &cells {
                if let Some(cell) = t.rows.get_mut(r).and_then(|r| r.cells.get_mut(c)) {
                    let mut empty = cell.blocks.iter().find_map(|b| b.as_paragraph()).cloned().unwrap_or_default();
                    let all = 0..empty.text.len();
                    para::delete(&mut empty, all);
                    empty.marks.clear();
                    cell.blocks = vec![Arc::new(Block::Paragraph(empty))];
                }
            }
        }
        self.drop_orphans(&before, &Refs::default());
        let mut path = table.clone();
        if let Some(&(row, cell)) = cells.first() {
            path.extend([Step::Cell { row, cell }, Step::Block(0)]);
        }
        self.sel = Range::caret(crate::nav::sanitize(self.tx.doc, &Position { story: *story, path, offset: 0 }));
    }

    fn delete_stretch(&mut self, story: Story, prefix: &[Step], from: End, to: End) {
        let block = |i| {
            let mut path = prefix.to_vec();
            path.push(Step::Block(i));
            access::block(self.tx.doc, story, &path).cloned()
        };
        let (Some(first), Some(last)) = (block(from.block), block(to.block)) else { return };
        let head = first.as_paragraph().zip(from.offset).map(|(p, o)| {
            let mut head = p.clone();
            para::delete(&mut head, o..p.text.len());
            head
        });
        let tail = last.as_paragraph().zip(to.offset).map(|(p, o)| {
            let mut tail = p.clone();
            para::delete(&mut tail, 0..o);
            tail
        });
        let (merged, offset) = match (head, tail) {
            _ if from.block == to.block => {
                let Some(mut p) = first.as_paragraph().cloned() else { return };
                let (a, b) = (from.offset.unwrap_or(0), to.offset.unwrap_or(p.text.len()));
                para::delete(&mut p, a..b);
                (Some(p), a)
            }
            (Some(mut head), Some(tail)) => {
                let offset = head.text.len();
                if offset == 0 {
                    // Nothing of the first paragraph is left: the second keeps its own shape.
                    head.style = tail.style.clone();
                    head.props = tail.props.clone();
                    head.list = tail.list;
                    head.mark = tail.mark.clone();
                }
                para::append(&mut head, &tail);
                (Some(head), offset)
            }
            (Some(head), None) => {
                let offset = head.text.len();
                (Some(head), offset)
            }
            (None, tail) => (tail, 0),
        };
        let new: Vec<Arc<Block>> = merged.into_iter().map(|p| Arc::new(Block::Paragraph(p))).collect();
        self.replace_blocks(story, prefix, from.block, to.block, new);
        self.caret_at(story, prefix, from.block, offset);
    }

    /// Replaces the blocks `from..=to` of a list, merging sections when they span several.
    pub(crate) fn replace_blocks(&mut self, story: Story, prefix: &[Step], from: usize, to: usize, mut new: Vec<Arc<Block>>) {
        let len = access::len(self.tx.doc, story, prefix);
        if to >= len || from > to {
            return;
        }
        // In the body, a section is a container of its own.
        let (mut start, mut end, mut across) = (0, len, false);
        if story == Story::Body && prefix.is_empty() {
            let (Some(a), Some(b)) = (self.tx.doc.locate(from), self.tx.doc.locate(to)) else { return };
            across = a.0 != b.0;
            start = from - a.1;
            end = to - b.1 + self.tx.doc.sections.get(b.0).map_or(0, |s| s.blocks.len());
        }
        let block = |i| {
            let mut path = prefix.to_vec();
            path.push(Step::Block(i));
            access::block(self.tx.doc, story, &path)
        };
        let mut before = Refs::default();
        (from..=to).filter_map(block).for_each(|b| before.add_blocks(std::slice::from_ref(b), 0));
        // The list must still end on a paragraph.
        let ends = match new.last() {
            _ if to + 1 < end => true,
            Some(b) => matches!(**b, Block::Paragraph(_)),
            None => from > start && matches!(block(from - 1).map(|b| &**b), Some(Block::Paragraph(_))),
        };
        if !ends {
            new.push(Arc::new(Block::Paragraph(Paragraph::default())));
        }
        let after = Refs::of(&new);
        if across {
            self.merge_sections(from, to, new, &mut before);
        } else {
            self.tx.splice(story, prefix, from, to - from + 1, new);
        }
        self.drop_orphans(&before, &after);
    }

    fn merge_sections(&mut self, from: usize, to: usize, new: Vec<Arc<Block>>, before: &mut Refs) {
        let (Some((a, i)), Some((b, j))) = (self.tx.doc.locate(from), self.tx.doc.locate(to)) else { return };
        let mut sections = self.tx.doc.sections.clone();
        // The merged section takes the page of the last one, as its break is the one that stays.
        for s in &sections[a..b] {
            for h in [&s.page.header, &s.page.footer] {
                [&h.default, &h.first, &h.even].into_iter().flatten().for_each(|l| before.add_blocks(l, 0));
            }
        }
        let mut blocks = sections[a].blocks[..i].to_vec();
        blocks.extend(new);
        blocks.extend_from_slice(&sections[b].blocks[j + 1..]);
        if !matches!(blocks.last().map(|b| &**b), Some(Block::Paragraph(_))) {
            blocks.push(Arc::new(Block::Paragraph(Paragraph::default())));
        }
        let merged = Section { blocks, start: sections[a].start, ..sections[b].clone() };
        sections.splice(a..=b, [merged]);
        self.tx.sections(sections);
    }
}
