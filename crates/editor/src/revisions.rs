//! Tracked changes: recording, accepting and rejecting.
//! Paragraph breaks and table rows carry no revision in the model, so changes to them apply at once.

use crate::Op;
use crate::access::{self, MAX_DEPTH};
use crate::delete::Refs;
use crate::para;
use rt_document::{Block, Mark, MarkKind, Paragraph, Range, Revision, RevisionKind};
use std::ops::Range as Bytes;
use std::sync::Arc;

fn is_text_revision(kind: &MarkKind) -> bool {
    matches!(kind, MarkKind::Revision(r) if matches!(r.kind, RevisionKind::Insertion | RevisionKind::Deletion))
}

/// Gives newly inserted text its own revision, never that of the text around it.
pub(crate) fn mark_inserted(p: &mut Paragraph, range: Bytes<usize>, revision: Option<Revision>) {
    para::remove_marks(p, range.clone(), &is_text_revision);
    if let Some(revision) = revision {
        para::add_mark(p, range, MarkKind::Revision(revision));
    }
}

/// Marks everything in pasted blocks as inserted.
pub(crate) fn mark_blocks(blocks: &mut [Arc<Block>], revision: &Revision, depth: usize) {
    for block in blocks {
        match Arc::make_mut(block) {
            Block::Paragraph(p) => {
                let all = 0..p.text.len();
                if !all.is_empty() {
                    mark_inserted(p, all, Some(revision.clone()));
                }
            }
            Block::Table(t) if depth < MAX_DEPTH => {
                t.rows.iter_mut().flat_map(|r| &mut r.cells).for_each(|c| mark_blocks(&mut c.blocks, revision, depth + 1));
            }
            Block::Table(_) => {}
        }
    }
}

pub(crate) fn is_deleted(p: &Paragraph, offset: usize) -> bool {
    p.marks.iter().any(|m| {
        matches!(&m.kind, MarkKind::Revision(r) if r.kind == RevisionKind::Deletion) && m.range.start <= offset && offset < m.range.end
    })
}

fn paragraph_refs(p: &Paragraph) -> Refs {
    let mut refs = Refs::default();
    refs.add_paragraph(p, 0);
    refs
}

/// Removes ranges of text, last first.
fn cut(p: &mut Paragraph, mut ranges: Vec<Bytes<usize>>) {
    ranges.sort_by_key(|r| std::cmp::Reverse(r.start));
    let mut limit = p.text.len();
    for r in ranges {
        let end = r.end.min(limit);
        if r.start < end {
            para::delete(p, r.start..end);
            limit = r.start;
        }
    }
}

impl Op<'_> {
    fn revision(&self, kind: RevisionKind) -> Revision {
        Revision { kind, author: self.author.to_owned(), date: self.date.to_owned() }
    }

    pub(crate) fn insertion(&self) -> Revision {
        self.revision(RevisionKind::Insertion)
    }

    pub(crate) fn deletion(&self) -> Revision {
        self.revision(RevisionKind::Deletion)
    }

    /// Marks the selection deleted; text the same author had inserted really goes.
    pub(crate) fn track_deletion(&mut self) {
        if self.sel.is_caret() {
            return;
        }
        let selected = self.selected();
        let start = self.sel.ordered().0.clone();
        let deletion = self.deletion();
        let author = self.author.to_owned();
        for (at, range) in selected {
            if range.is_empty() {
                continue;
            }
            let Some(p) = self.tx.para_mut(&at) else { continue };
            let before = paragraph_refs(p);
            let own: Vec<Bytes<usize>> = p
                .marks
                .iter()
                .filter(|m| matches!(&m.kind, MarkKind::Revision(r) if r.kind == RevisionKind::Insertion && r.author == author))
                .map(|m| m.range.start.max(range.start)..m.range.end.min(range.end))
                .filter(|r| r.start < r.end)
                .collect();
            if !p.marks.iter().any(|m| {
                matches!(&m.kind, MarkKind::Revision(r) if r.kind == RevisionKind::Deletion)
                    && m.range.start <= range.start
                    && m.range.end >= range.end
            }) {
                para::add_mark(p, range, MarkKind::Revision(deletion.clone()));
            }
            cut(p, own);
            let after = paragraph_refs(p);
            // Paragraph by paragraph: a frame around this one still lists what it just lost.
            self.drop_orphans(&before, &after);
        }
        self.sel = Range::caret(crate::nav::sanitize(self.tx.doc, &start));
    }

    pub(crate) fn track_changes(&mut self, on: bool) {
        if self.tx.doc.settings.track_changes != on {
            let mut settings = self.tx.doc.settings.clone();
            settings.track_changes = on;
            self.tx.settings(settings);
        }
    }

    /// Accepts or rejects the changes touched by the selection, or all of them.
    pub(crate) fn review(&mut self, all: bool, accept: bool) {
        let targets = if all {
            access::all_paragraphs(self.tx.doc).into_iter().map(|(at, p)| (at, 0..p.text.len())).collect()
        } else {
            self.selected()
        };
        for (at, range) in targets {
            let touched =
                |m: &Mark| matches!(m.kind, MarkKind::Revision(_)) && (all || (m.range.start <= range.end && m.range.end >= range.start));
            if !access::paragraph(self.tx.doc, &at).is_some_and(|p| p.marks.iter().any(touched)) {
                continue;
            }
            let Some(p) = self.tx.para_mut(&at) else { continue };
            let before = paragraph_refs(p);
            let (taken, kept): (Vec<Mark>, Vec<Mark>) = std::mem::take(&mut p.marks).into_iter().partition(touched);
            p.marks = kept;
            let mut removed = Vec::new();
            for mark in taken {
                let MarkKind::Revision(revision) = mark.kind else { continue };
                match revision.kind {
                    RevisionKind::Insertion if !accept => removed.push(mark.range),
                    RevisionKind::Deletion if accept => removed.push(mark.range),
                    RevisionKind::Format(old, style) if !accept => {
                        para::format_range(p, mark.range, &mut |run| (run.props, run.style) = ((*old).clone(), style.clone()));
                    }
                    _ => {}
                }
            }
            cut(p, removed);
            p.normalize();
            let after = paragraph_refs(p);
            self.drop_orphans(&before, &after);
        }
        self.sel = Range::caret(self.sel.head.clone());
    }
}
