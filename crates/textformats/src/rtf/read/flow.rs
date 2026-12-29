//! Text, paragraphs, group ends and the end of the file.

use super::{Dest, Opened, Reader, State};
use crate::build;
use crate::rtf::styles::Entry;
use crate::rtf::tables::Story;
use rt_core::{Error, Result};
use rt_document::{
    CharProps, Comment, CommentId, Document, Inline, ListRef, Mark, MarkKind, NoteKind, Paragraph, Revision, RevisionKind, StyleId,
};
use std::sync::Arc;

impl Reader {
    pub(in crate::rtf) fn story(&mut self) -> &mut Story {
        if self.stories.is_empty() {
            self.stories.push(Story::default());
        }
        let last = self.stories.len() - 1;
        &mut self.stories[last]
    }

    pub(in crate::rtf) fn story_text(&mut self, text: &str) {
        let text = match std::mem::take(&mut self.drop_space) {
            true => text.strip_prefix(' ').unwrap_or(text),
            false => text,
        };
        if text.is_empty() {
            return;
        }
        let chr = self.state.chr.clone();
        let style = chr.style.and_then(|n| self.styles.character.get(&n).cloned());
        let mut props = chr.props;
        if props.font.is_none() {
            props.font = self.header.font_name(chr.font.unwrap_or(self.default_font));
        }
        let author = usize::try_from(chr.author).ok().and_then(|n| self.header.authors.get(n).cloned()).unwrap_or_default();
        let revision = match (chr.deleted, chr.inserted) {
            (true, _) => Some(RevisionKind::Deletion),
            (_, true) => Some(RevisionKind::Insertion),
            _ => None,
        };
        let p = &mut self.story().para;
        let start = p.text.len();
        build::push_text(p, text, style.as_ref(), &props);
        let end = p.text.len();
        if let Some(kind) = revision.filter(|_| end > start) {
            let kind = MarkKind::Revision(Revision { kind, author, date: String::new() });
            match p.marks.iter_mut().rev().take(8).find(|m| m.kind == kind && m.range.end == start) {
                Some(mark) => mark.range.end = end,
                None => p.marks.push(Mark { range: start..end, kind }),
            }
        }
    }

    pub(in crate::rtf) fn inline(&mut self, inline: Inline) {
        let mut props = self.state.chr.props.clone();
        if props.font.is_none() {
            props.font = self.header.font_name(self.state.chr.font.unwrap_or(self.default_font));
        }
        build::push_inline(&mut self.story().para, inline, None, &props);
    }

    fn level(&self) -> usize {
        let par = &self.state.par;
        (if par.in_table { par.depth.max(1) } else { par.depth }) as usize
    }

    /// Ends the paragraph: the style is now known, so formats are reduced to what differs from it.
    pub(in crate::rtf) fn paragraph(&mut self, level: usize) {
        let mut p = std::mem::take(&mut self.story().para);
        let par = self.state.par.clone();
        if let Some(style) = self.styles.paragraph.get(&par.style) {
            p.style = style.clone();
        }
        p.list = par.list.map(|ls| {
            let list = self.header.list(&mut self.doc, ls);
            ListRef { list, level: par.level, restart: self.header.restarts.remove(&ls) }
        });
        // Outline numbering that shows nothing is how headings are written, not a list.
        let outline = self.doc.styles.chain(&p.style).iter().any(|s| s.para.outline_level.is_some_and(|l| l > 0));
        if outline && p.list.is_some_and(|l| !self.header.shows_marker(&self.doc, l)) {
            p.list = None;
        }
        let base = self.doc.para_format(&Paragraph { style: p.style.clone(), list: p.list, ..Paragraph::default() });
        p.props = crate::rtf::styles::diff_para(&par.props, p.list.is_some(), &base);
        let font = self.header.font_name(self.default_font).unwrap_or_else(|| "Times New Roman".into());
        for run in &mut p.runs {
            run.props = match run.style.as_ref().is_some_and(|s| s.0 == "FootnoteReference") {
                true => CharProps::default(),
                false => self.styles.run_props(&self.doc, &p.style, run.style.as_ref(), &run.props, &font),
            };
        }
        let mut mark = self.state.chr.props.clone();
        if mark.font.is_none() {
            mark.font = self.header.font_name(self.state.chr.font.unwrap_or(self.default_font));
        }
        p.mark = self.styles.run_props(&self.doc, &p.style, None, &mark, &font);
        p.normalize();
        self.paragraphs += 1;
        self.story().push(level, p);
    }

    pub(in crate::rtf) fn end_paragraph(&mut self) {
        let level = self.level();
        self.paragraph(level);
    }

    /// Ends a paragraph only if something is in it.
    pub(in crate::rtf) fn end_pending(&mut self) {
        let p = &self.story().para;
        if !p.text.is_empty() || !p.marks.is_empty() {
            self.end_paragraph();
        }
    }

    pub(in crate::rtf) fn close(&mut self, parent: &State) {
        let inner = self.state.dest;
        match self.state.opened {
            Some(Opened::Note { endnote }) => self.close_note(endnote),
            Some(Opened::HeaderFooter { footer, which }) => self.close_header(footer, which),
            Some(Opened::Comment) => self.close_comment(),
            Some(Opened::Picture) => self.close_picture(parent.dest),
            Some(Opened::Field) => self.close_field(),
            Some(Opened::Buffer) => self.close_buffer(inner),
            Some(Opened::OldList) | None => {}
        }
        if inner == Dest::FontTable && !self.buffer.trim().is_empty() {
            self.commit_font();
        }
        if inner == Dest::StyleSheet && parent.dest == Dest::StyleSheet {
            self.close_style();
        }
        if inner == Dest::StyleSheet && parent.dest != Dest::StyleSheet {
            let entries = std::mem::take(&mut self.entries);
            let font = self.header.font_name(self.default_font).unwrap_or_else(|| "Times New Roman".into());
            self.styles.define(&mut self.doc, entries, &font);
        }
    }

    fn close_style(&mut self) {
        let name = std::mem::take(&mut self.buffer);
        let name = name.trim().trim_end_matches(';').trim();
        if name.is_empty() || self.entries.len() >= 2_000 {
            return;
        }
        let mut entry = self.entries.pop().filter(|e| e.name.is_empty()).unwrap_or_default();
        entry.name = name.chars().filter(|c| !c.is_control()).take(100).collect();
        if !entry.character {
            entry.number = self.state.par.style;
        }
        (entry.chr, entry.par) = (self.state.chr.clone(), self.state.par.clone());
        self.entries.push(entry);
    }

    /// The entry of the style group being read.
    pub(in crate::rtf) fn entry(&mut self) -> &mut Entry {
        if self.entries.last().is_none_or(|e| !e.name.is_empty()) {
            self.entries.push(Entry::default());
        }
        let last = self.entries.len() - 1;
        &mut self.entries[last]
    }

    fn pop_story(&mut self) -> Option<Story> {
        if self.stories.len() < 2 {
            return None;
        }
        self.end_pending();
        self.stories.pop()
    }

    fn close_note(&mut self, endnote: bool) {
        let Some(story) = self.pop_story() else { return };
        let kind = if endnote { NoteKind::Endnote } else { NoteKind::Footnote };
        let id = build::add_note(&mut self.doc, kind, story.finish());
        let style = StyleId::from("FootnoteReference");
        build::push_inline(&mut self.story().para, Inline::Note(id), Some(&style), &CharProps::default());
    }

    fn close_header(&mut self, footer: bool, which: u8) {
        let Some(story) = self.pop_story() else { return };
        let blocks = Some(build::close_blocks(story.finish()));
        let page = &mut self.section.page;
        let target = if footer { &mut page.footer } else { &mut page.header };
        match which {
            1 => target.first = blocks,
            2 => target.even = blocks,
            _ => target.default = blocks,
        }
    }

    fn close_comment(&mut self) {
        let Some(story) = self.pop_story() else { return };
        let id = CommentId(self.doc.comments.len() as u32 + 1);
        let comment = Comment {
            author: std::mem::take(&mut self.comment_author),
            initials: std::mem::take(&mut self.comment_initials),
            date: String::new(),
            blocks: build::close_blocks(story.finish()),
            parent: None,
            resolved: false,
        };
        self.doc.comments.insert(id, Arc::new(comment));
        let range = self.comment_range.take().and_then(|r| self.ranges.remove(&r));
        let serial = self.story().serial;
        let p = &mut self.story().para;
        let end = p.text.len();
        let start = match range {
            Some((s, at)) if s == serial => at.min(end),
            Some(_) => 0,
            None => end,
        };
        p.marks.push(Mark { range: start..end, kind: MarkKind::Comment(id) });
    }

    pub(in crate::rtf) fn finish(mut self) -> Result<Document> {
        self.flush_bytes();
        // Groups left open by a truncated file are closed as if they ended here.
        while self.stories.len() > 1 {
            self.pop_story();
        }
        let story = self.story();
        if !story.para.text.is_empty() || !story.para.marks.is_empty() {
            self.end_paragraph();
        }
        let Some(story) = self.stories.pop() else { return Err(Error::invalid("rtf", "no content")) };
        let mut section = self.section;
        section.blocks = build::close_blocks(story.finish());
        self.sections.push(section);
        self.doc.sections = self.sections;
        Ok(self.doc)
    }
}
