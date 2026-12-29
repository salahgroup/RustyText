//! Typing, Enter, Backspace, Delete and breaks.

use crate::Op;
use crate::access;
use crate::para::{self, Format};
use crate::select::{self, Span};
use rt_core::NodeId;
use rt_document::{Block, Inline, ListRef, OBJECT, Paragraph, Position, Range, Section, SectionStart, Step, Story};
use std::sync::Arc;

/// Longest text one command inserts, and most lines.
const MAX_INSERT: usize = 4 << 20;
const MAX_LINES: usize = 100_000;

fn parent(path: &[Step]) -> (&[Step], usize) {
    match path.split_last() {
        Some((Step::Block(i), prefix)) => (prefix, *i),
        _ => (&[], 0),
    }
}

impl Op<'_> {
    pub(crate) fn current(&self) -> Option<&Paragraph> {
        access::paragraph(self.tx.doc, &self.sel.head)
    }

    pub(crate) fn set_caret(&mut self, offset: usize) {
        self.sel.head.offset = offset;
        self.sel.anchor = self.sel.head.clone();
    }

    fn typing_format(&self) -> Format {
        let head = &self.sel.head;
        let mut format = self.current().map_or_else(Format::default, |p| para::format_at(p, head.offset));
        if let Some((_, props)) = &self.pending {
            format.props.apply(props);
        }
        format
    }

    /// Removes the selection, or marks it deleted when changes are tracked.
    pub(crate) fn erase_selection(&mut self) {
        if self.tx.doc.settings.track_changes {
            self.track_deletion();
        } else {
            self.delete_selection();
        }
    }

    pub(crate) fn insert(&mut self, text: &str) {
        let text = &text[..para::floor(text, MAX_INSERT)];
        self.erase_selection();
        // A selection of cells leaves a caret; anything else is collapsed by now.
        self.sel = Range::caret(self.sel.head.clone());
        let clean = |line: &str| -> String { line.chars().filter(|&c| c != OBJECT && (c == '\t' || !c.is_control())).collect() };
        if text == "\n" {
            self.split_paragraph();
        } else if text.contains('\n') {
            let lines = text.split('\n').take(MAX_LINES).map(clean).collect();
            self.insert_lines(lines);
        } else if !clean(text).is_empty() {
            self.put_text(&clean(text));
        }
    }

    /// Inserts several lines as paragraphs shaped like the current one.
    fn insert_lines(&mut self, lines: Vec<String>) {
        let format = self.typing_format();
        let Some(current) = self.current() else { return };
        let mut shape = para::slice(current, 0..0);
        shape.list = shape.list.map(|l| ListRef { restart: None, ..l });
        shape.props.page_break_before = None;
        shape.marks.clear();
        let blocks = lines.iter().map(|line| {
            let mut p = shape.clone();
            p.id = NodeId::new();
            para::insert_text(&mut p, 0, line, &format);
            Arc::new(Block::Paragraph(p))
        });
        let blocks = blocks.collect();
        self.pending = None;
        self.insert_blocks(blocks);
    }

    /// Inserts characters at the caret.
    pub(crate) fn put_text(&mut self, text: &str) {
        let format = self.typing_format();
        let at = self.sel.head.clone();
        let track = self.tx.doc.settings.track_changes;
        let revision = track.then(|| self.insertion());
        let Some(p) = self.tx.para_mut(&at) else { return };
        para::insert_text(p, at.offset, text, &format);
        crate::revisions::mark_inserted(p, at.offset..at.offset + text.len(), revision);
        self.pending = None;
        self.set_caret(at.offset + text.len());
    }

    pub(crate) fn insert_plain(&mut self, text: &str) {
        self.erase_selection();
        self.sel = Range::caret(self.sel.head.clone());
        self.put_text(text);
    }

    /// Inserts an object at the caret.
    pub(crate) fn insert_break(&mut self, inline: Inline) {
        self.erase_selection();
        self.sel = Range::caret(self.sel.head.clone());
        let format = self.typing_format();
        let at = self.sel.head.clone();
        let revision = self.tx.doc.settings.track_changes.then(|| self.insertion());
        let Some(p) = self.tx.para_mut(&at) else { return };
        para::insert_inline(p, at.offset, inline, &format);
        let end = at.offset + OBJECT.len_utf8();
        crate::revisions::mark_inserted(p, at.offset..end, revision);
        self.set_caret(end);
    }

    pub(crate) fn enter(&mut self) {
        self.erase_selection();
        self.sel = Range::caret(self.sel.head.clone());
        let Some(p) = self.current() else { return };
        // Enter on an empty list item leaves the list, one level at a time.
        if let Some(list) = self.tx.doc.list_of(p).filter(|_| p.text.is_empty()) {
            if list.level > 0 {
                self.list_level(-1);
            } else {
                self.leave_list();
            }
            return;
        }
        self.split_paragraph();
    }

    /// Takes the current paragraph out of its list, even one given by its style.
    pub(crate) fn leave_list(&mut self) {
        let at = self.sel.head.clone();
        let Some(p) = self.current() else { return };
        let from_style = self.tx.doc.styles.chain(&p.style).iter().any(|s| s.list.is_some());
        let none = ListRef { list: rt_document::ListId(0), level: 0, restart: None };
        if let Some(p) = self.tx.para_mut(&at) {
            p.list = from_style.then_some(none);
            if p.style.0 == "ListParagraph" {
                p.style = rt_document::StyleId::normal();
            }
        }
    }

    /// Cuts the paragraph at the caret and moves to the second part.
    pub(crate) fn split_paragraph(&mut self) {
        let at = self.sel.head.clone();
        let format = self.typing_format();
        let Some(p) = self.current() else { return };
        let at_end = at.offset == p.text.len();
        let next = self.tx.doc.styles.styles.get(&p.style).and_then(|s| s.next.clone());
        let next = next.filter(|n| at_end && *n != p.style && self.tx.doc.styles.styles.contains_key(n));
        let mut first = p.clone();
        let mut second = para::split(&mut first, at.offset);
        second.id = NodeId::new();
        second.list = second.list.map(|l| ListRef { restart: None, ..l });
        if let Some(style) = next {
            second.style = style;
            second.props = Default::default();
            second.list = None;
            second.mark = Default::default();
        } else {
            if at_end {
                second.mark = format.props.clone();
            }
            // A page break before stays with the first part only.
            second.props.page_break_before = None;
        }
        let (prefix, i) = parent(&at.path);
        let new = vec![Arc::new(Block::Paragraph(first)), Arc::new(Block::Paragraph(second))];
        self.tx.splice(at.story, prefix, i, 1, new);
        self.pending = None;
        self.caret_at(at.story, prefix, i + 1, 0);
    }

    /// Joins the paragraph at `index` of a list with the one after it.
    fn join(&mut self, story: Story, prefix: &[Step], index: usize) {
        let block = |i| {
            let mut path = prefix.to_vec();
            path.push(Step::Block(i));
            access::block(self.tx.doc, story, &path)
        };
        let (Some(a), Some(b)) = (block(index), block(index + 1)) else { return };
        let (Some(a), Some(b)) = (a.as_paragraph(), b.as_paragraph()) else { return };
        let offset = a.text.len();
        let mut joined = a.clone();
        if a.text.is_empty() {
            joined = b.clone();
        } else {
            para::append(&mut joined, b);
        }
        self.replace_blocks(story, prefix, index, index + 1, vec![Arc::new(Block::Paragraph(joined))]);
        self.caret_at(story, prefix, index, offset);
    }

    pub(crate) fn backspace(&mut self, word: bool) {
        if !self.sel.is_caret() {
            return self.erase_selection();
        }
        let at = self.sel.head.clone();
        let Some(p) = self.current() else { return };
        if at.offset > 0 {
            let start = if word { para::prev_word(&p.text, at.offset) } else { para::prev_grapheme(&p.text, at.offset) };
            self.sel.anchor.offset = start;
            return self.erase_selection();
        }
        if self.tx.doc.list_of(p).is_some() {
            return self.leave_list();
        }
        let empty = p.text.is_empty();
        let (prefix, i) = parent(&at.path);
        let Some(previous) = i.checked_sub(1) else { return };
        let mut path = prefix.to_vec();
        path.push(Step::Block(previous));
        match access::block(self.tx.doc, at.story, &path).map(|b| &**b) {
            Some(Block::Paragraph(_)) => self.join(at.story, prefix, previous),
            Some(Block::Table(_)) => {
                let after = access::edge_paragraph(self.tx.doc, at.story, path, true);
                if empty && i + 1 < access::len(self.tx.doc, at.story, prefix) {
                    self.replace_blocks(at.story, prefix, i, i, Vec::new());
                }
                if let Some(path) = after {
                    self.sel = Range::caret(Position { story: at.story, path, offset: usize::MAX });
                    self.sel = Range::caret(crate::nav::sanitize(self.tx.doc, &self.sel.head));
                }
            }
            None => {}
        }
    }

    pub(crate) fn delete_forward(&mut self, word: bool) {
        if !self.sel.is_caret() {
            return self.erase_selection();
        }
        let at = self.sel.head.clone();
        let Some(p) = self.current() else { return };
        if at.offset < p.text.len() {
            let end = if word { para::next_word(&p.text, at.offset) } else { para::next_grapheme(&p.text, at.offset) };
            self.sel.head.offset = end;
            self.sel.anchor = at;
            let tracked = self.tx.doc.settings.track_changes;
            self.erase_selection();
            // Deleted text stays when tracked: step over it, or Delete would be stuck.
            if tracked && self.current().is_some_and(|p| crate::revisions::is_deleted(p, self.sel.head.offset)) {
                self.set_caret(end);
            }
            return;
        }
        let empty = p.text.is_empty();
        let (prefix, i) = parent(&at.path);
        let len = access::len(self.tx.doc, at.story, prefix);
        let mut path = prefix.to_vec();
        path.push(Step::Block(i + 1));
        match access::block(self.tx.doc, at.story, &path).map(|b| &**b) {
            Some(Block::Paragraph(_)) if i + 1 < len => self.join(at.story, prefix, i),
            Some(Block::Table(_)) if empty => {
                self.replace_blocks(at.story, prefix, i, i, Vec::new());
                self.caret_at(at.story, prefix, i, 0);
            }
            _ => {}
        }
    }

    /// Starts a new section at the caret; only in the body, outside tables.
    pub(crate) fn section_break(&mut self, start: SectionStart) {
        if self.sel.head.story != Story::Body || self.sel.head.path.len() != 1 {
            return;
        }
        self.erase_selection();
        self.sel = Range::caret(self.sel.head.clone());
        if self.sel.head.path.len() != 1 {
            return;
        }
        self.split_paragraph();
        let (_, block) = parent(&self.sel.head.path);
        let Some((s, i)) = self.tx.doc.locate(block) else { return };
        let mut sections = self.tx.doc.sections.clone();
        if i == 0 || sections.len() >= 10_000 {
            return;
        }
        let blocks = sections[s].blocks.split_off(i);
        // Headers are inherited from the section before, so the new one starts without its own.
        let mut page = sections[s].page.clone();
        page.header = Default::default();
        page.footer = Default::default();
        page.number_start = None;
        sections.insert(s + 1, Section { id: NodeId::new(), start, page, blocks });
        self.tx.sections(sections);
    }

    pub(crate) fn tab(&mut self, back: bool) {
        let span = select::span(self.tx.doc, &self.sel);
        let head = &self.sel.head;
        let in_cell = head.path.len() > 1;
        let listed = self.current().is_some_and(|p| self.tx.doc.list_of(p).is_some());
        let several = matches!(&span, Span::Text { from, to, .. } if from.block != to.block);
        if listed && (back || several || head.offset == 0) {
            self.list_level(if back { -1 } else { 1 });
        } else if in_cell {
            self.next_cell(back);
        } else if !back {
            self.insert_plain("\t");
        }
    }
}
