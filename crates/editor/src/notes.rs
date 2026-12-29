//! Footnotes, endnotes and comments.

use crate::Op;
use crate::access;
use crate::para;
use rt_document::{Block, Comment, CommentId, Inline, MarkKind, Note, NoteId, NoteKind, Paragraph, Position, Range, Story, StyleId};
use std::sync::Arc;

fn lines(text: &str, style: StyleId) -> Vec<Arc<Block>> {
    text.split('\n')
        .map(|line| {
            let clean: String = line.chars().filter(|&c| c != rt_document::OBJECT && (c == '\t' || !c.is_control())).collect();
            Arc::new(Block::Paragraph(Paragraph { style: style.clone(), ..Paragraph::new(&clean) }))
        })
        .collect()
}

impl Op<'_> {
    pub(crate) fn insert_note(&mut self, kind: NoteKind) {
        if !access::in_body(self.tx.doc, self.sel.head.story) {
            return;
        }
        // Keep the text: the reference goes after the selection.
        self.sel = Range::caret(self.sel.ordered().1.clone());
        let Some(free) = self.tx.doc.notes.keys().next_back().map_or(Some(1), |id| id.0.checked_add(1)) else { return };
        let id = NoteId(free);
        let at = self.sel.head.clone();
        let reference = StyleId::from("FootnoteReference");
        let known = |s: &StyleId| self.tx.doc.styles.styles.contains_key(s);
        let mut format = self.current().map_or_else(Default::default, |p| para::format_at(p, at.offset));
        format.style = known(&reference).then_some(reference);
        let text = StyleId::from("FootnoteText");
        let text = if known(&text) { text } else { StyleId::normal() };
        self.tx.note(id, Some(Note { kind, custom: None, blocks: lines("", text) }));
        let Some(p) = self.tx.para_mut(&at) else { return };
        para::insert_inline(p, at.offset, Inline::Note(id), &format);
        if let Some(start) = access::story_edge(self.tx.doc, Story::Note(id), false) {
            self.sel = Range::caret(start);
        }
    }

    fn comment_with(&self, text: &str, parent: Option<CommentId>) -> Comment {
        Comment {
            author: self.author.to_owned(),
            initials: self.author.split_whitespace().filter_map(|w| w.chars().next()).collect(),
            date: self.date.to_owned(),
            blocks: lines(text, StyleId::normal()),
            parent,
            resolved: false,
        }
    }

    fn free_comment(&self) -> Option<CommentId> {
        self.tx.doc.comments.keys().next_back().map_or(Some(1), |id| id.0.checked_add(1)).map(CommentId)
    }

    pub(crate) fn insert_comment(&mut self, text: &str) {
        if let Story::Comment(_) = self.sel.head.story {
            return;
        }
        let Some(id) = self.free_comment() else { return };
        let selected = self.selected();
        if selected.is_empty() {
            return;
        }
        self.tx.comment(id, Some(self.comment_with(text, None)));
        for (at, range) in selected {
            if let Some(p) = self.tx.para_mut(&at) {
                para::add_mark(p, range, MarkKind::Comment(id));
            }
        }
    }

    pub(crate) fn reply_comment(&mut self, to: CommentId, text: &str) {
        let Some(target) = self.tx.doc.comments.get(&to) else { return };
        // Replies to a reply join the same thread.
        let root = target.parent.filter(|p| self.tx.doc.comments.contains_key(p)).unwrap_or(to);
        let Some(id) = self.free_comment() else { return };
        self.tx.comment(id, Some(self.comment_with(text, Some(root))));
    }

    pub(crate) fn resolve_comment(&mut self, id: CommentId, resolved: bool) {
        if let Some(mut comment) = self.tx.doc.comments.get(&id).map(|c| (**c).clone()) {
            comment.resolved = resolved;
            self.tx.comment(id, Some(comment));
        }
    }

    pub(crate) fn delete_comment(&mut self, id: CommentId) {
        if !self.tx.doc.comments.contains_key(&id) {
            return;
        }
        let gone: Vec<CommentId> =
            std::iter::once(id).chain(self.tx.doc.comments.iter().filter(|(_, c)| c.parent == Some(id)).map(|(id, _)| *id)).collect();
        let marked = |k: &MarkKind| matches!(k, MarkKind::Comment(c) if gone.contains(c));
        let holders: Vec<Position> = access::all_paragraphs(self.tx.doc)
            .into_iter()
            .filter(|(_, p)| p.marks.iter().any(|m| marked(&m.kind)))
            .map(|(at, _)| at)
            .collect();
        for at in holders {
            if let Some(p) = self.tx.para_mut(&at) {
                p.marks.retain(|m| !marked(&m.kind));
            }
        }
        self.remove_comment(id);
    }
}
