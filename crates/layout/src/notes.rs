//! Footnotes at the foot of the page, endnotes after the text.

use crate::compat;
use crate::measure::Measured;
use crate::paginate::Pager;
use crate::place::{self, Target};
use crate::units::{Unit, stack};
use rt_core::{Length, Point, Rect};
use rt_document::{Block, NoteId, NoteKind, Step, Story};
use rt_scene::Stroke;
use std::sync::Arc;

/// Label gap of a note number: the text of the note holds its own space, without a tab.
pub(crate) const NO_GAP: Length = Length(-1);

/// The line between the text and the notes.
struct Separator {
    /// Height it takes above the first note.
    room: Length,
    /// Place of the line under the top of that room.
    line: Length,
    length: Length,
}

#[derive(Clone)]
pub(crate) struct NoteBlock {
    pub id: NoteId,
    pub units: Vec<Unit>,
    pub height: Length,
}

impl Pager<'_, '_> {
    /// Word gives the line a paragraph of its own, 2 inches long; OpenDocument 1 mm around a quarter of the width.
    fn separator(&mut self) -> Separator {
        let width = self.st.page.body.size.width;
        if !compat::word(self.m.env.doc) {
            let (margin, half) = (Length::mm(1.0), Length::pt(0.25));
            return Separator { room: (margin + half) * 2, line: margin + half, length: width / 4 };
        }
        let height = self.m.default_line_height(width);
        Separator { room: height, line: height.scale(0.56), length: Length::inches(2.0).min(width) }
    }

    fn rule(&mut self, top: Length, separator: &Separator) {
        let body = self.st.page.body;
        let y = top + separator.line;
        let stroke = Stroke { color: rt_core::Color::BLACK, width: Length::pt(0.5), dash: Vec::new() };
        let from = Point::new(body.origin.x, y);
        let to = Point::new(body.origin.x + separator.length, y);
        self.st.page.items.push(place::Placed::Rule { from, to, stroke });
    }

    fn footnote(&mut self, id: NoteId) -> Option<NoteBlock> {
        let doc = self.m.env.doc;
        let note = doc.notes.get(&id).filter(|n| n.kind == NoteKind::Footnote)?;
        if self.st.notes.iter().any(|n| n.id == id) {
            return None;
        }
        let width = self.st.page.body.size.width;
        let label = self.note_label(id);
        let measured: Vec<Measured> =
            note.blocks.iter().enumerate().map(|(i, b)| self.note_block(b, width, label.as_deref().filter(|_| i == 0))).collect();
        let (units, height) = stack(measured.into_iter());
        Some(NoteBlock { id, units, height })
    }

    /// The number shown before a footnote on this page.
    fn note_label(&self, id: NoteId) -> Option<String> {
        let doc = self.m.env.doc;
        let settings = &doc.settings.footnotes;
        let custom = doc.notes.get(&id).is_some_and(|n| n.custom.is_some());
        if settings.restart == rt_document::Restart::EachPage && !custom {
            let next = settings.start.saturating_add(u32::try_from(self.st.notes.len()).unwrap_or(0));
            return Some(settings.format.write(next));
        }
        self.m.numbers.notes.get(&id).cloned()
    }

    /// A block of a note; the first paragraph starts with the note's number.
    fn note_block(&mut self, block: &Arc<Block>, width: Length, label: Option<&str>) -> Measured {
        let context = self.context();
        if let (Some(label), Block::Paragraph(p)) = (label, &**block) {
            let mut values = self.m.values(p, &context);
            // The text of the note holds its own gap after the number.
            values.label = Some((label.to_owned(), self.m.env.doc.mark_format(p), NO_GAP));
            if let Some(para) = self.m.para_with(block, width, values) {
                return Measured::Para(para);
            }
        }
        self.m.block(block, width, &context, 0)
    }

    /// Room the notes of this page take once those of `more` are added.
    pub(crate) fn notes_room(&mut self, more: &[NoteId]) -> Length {
        let mut height: Length = self.st.notes.iter().map(|n| n.height).sum();
        let mut any = !self.st.notes.is_empty();
        if !any && more.is_empty() {
            return Length::ZERO;
        }
        let separator = self.separator().room;
        for &id in more {
            if let Some(note) = self.footnote(id) {
                // A long note may continue on the next page: only its first line must fit here.
                let first = note.units.first().map_or(Length::ZERO, |u| u.height);
                let whole = height + note.height + separator;
                let room = self.st.bottom - self.st.y;
                height += if whole < room / 2 { note.height } else { first };
                any = true;
            }
        }
        if any { height + separator } else { Length::ZERO }
    }

    pub(crate) fn add_notes(&mut self, ids: &[NoteId]) {
        for &id in ids {
            if let Some(note) = self.footnote(id) {
                self.st.notes.push(note);
            }
        }
    }

    pub(crate) fn take_carried(&mut self) {
        self.st.notes = std::mem::take(&mut self.st.carried);
    }

    /// Draws the notes of the page from the bottom of the body; what overflows goes to the next page.
    pub(crate) fn place_notes(&mut self) {
        let notes = std::mem::take(&mut self.st.notes);
        if notes.is_empty() {
            return;
        }
        let separator = self.separator();
        let body = self.st.page.body;
        let used = self.st.deepest.max(self.st.y - self.st.overhang);
        let free = (body.bottom() - used - separator.room).max(Length::ZERO);
        let mut shown = Vec::new();
        let mut height = Length::ZERO;
        for mut note in notes {
            if !self.st.carried.is_empty() {
                self.st.carried.push(note);
                continue;
            }
            let lead = note.units.first().map_or(Length::ZERO, |u| u.top);
            let fits = note.units.iter().take_while(|u| height + u.top + u.height - lead <= free).count();
            // An empty page takes at least one line, or a huge line would be carried forever.
            let fits = fits.max(usize::from(height == Length::ZERO && self.st.empty));
            if fits < note.units.len() {
                let rest = note.units.split_off(fits);
                let start = rest.first().map_or(Length::ZERO, |u| u.top);
                let left = (note.height - start).max(Length::ZERO);
                self.st.carried.push(NoteBlock { id: note.id, units: rest, height: left });
                note.height = note.units.last().map_or(Length::ZERO, |u| u.top + u.height);
            }
            if !note.units.is_empty() {
                height += note.height;
                shown.push(note);
            }
        }
        if shown.is_empty() {
            return;
        }
        let mut y = body.bottom() - height;
        self.rule(y - separator.room, &separator);
        let context = self.context();
        for note in shown {
            let area = Rect::new(body.origin.x, y, body.size.width, note.height);
            let target = Target { story: Story::Note(note.id), path: &[], area, page: context };
            let lead = note.units.first().map_or(Length::ZERO, |u| u.top);
            place::units(self.m, &mut self.st.page.items, &note.units, Point::new(body.origin.x, y + lead), &target);
            y += note.height;
        }
    }

    /// In the order of their references: after the text for Word, on pages of their own for OpenDocument.
    pub(crate) fn endnotes(&mut self) {
        let doc = self.m.env.doc;
        let mut notes: Vec<(NoteId, &rt_document::Note)> = doc
            .notes
            .iter()
            .filter(|(id, n)| n.kind == NoteKind::Endnote && self.m.numbers.notes.contains_key(id))
            .map(|(id, n)| (*id, &**n))
            .collect();
        notes.sort_by_key(|(id, _)| *id);
        if notes.is_empty() {
            return;
        }
        self.cursor = None;
        if compat::word(doc) {
            let separator = self.separator();
            if self.st.y + separator.room > self.st.bottom && !self.st.empty {
                self.next_column();
            }
            self.rule(self.st.y, &separator);
            self.st.y += separator.room;
            self.st.previous = None;
        } else {
            self.endnote_page();
        }
        for (id, note) in notes {
            let label = self.m.numbers.notes.get(&id).cloned();
            for (i, block) in note.blocks.iter().enumerate() {
                let path = [Step::Block(i)];
                match &**block {
                    Block::Paragraph(_) => {
                        let width = self.column().1;
                        let Measured::Para(para) = self.note_block(block, width, label.as_deref().filter(|_| i == 0)) else {
                            continue;
                        };
                        self.note_paragraph(para, Story::Note(id), &path);
                    }
                    Block::Table(_) => self.table(block, &path),
                }
            }
        }
    }

    /// Lines of an endnote, moving on when a column is full.
    fn note_paragraph(&mut self, para: Arc<crate::types::ParaBox>, story: Story, path: &[Step]) {
        let mut from = 0;
        if !self.st.empty {
            self.st.y += crate::units::gap(self.st.previous.as_deref(), Some(&para));
        }
        while from < para.lines.len() && self.done.len() < crate::paginate::MAX_PAGES {
            let start = para.lines.get(from).map_or(Length::ZERO, |l| l.top);
            let free = self.st.bottom - self.st.y;
            let fits = para.lines.iter().skip(from).take_while(|l| l.top + l.height - start <= free).count();
            if fits == 0 && !self.st.empty {
                self.next_column();
                continue;
            }
            let end = from + fits.max(1);
            let column = self.column();
            let area = Rect::new(column.0, self.st.top, column.1, self.st.bottom - self.st.top);
            let run = place::TextRun {
                at: Point::new(column.0, self.st.y),
                para: para.clone(),
                lines: from..end,
                story,
                path: path.to_vec(),
                area,
                edges: (from == 0, end == para.lines.len()),
            };
            let context = self.context();
            place::lines(self.m, &mut self.st.page.items, run, &context);
            self.st.y += para.lines.get(end - 1).map_or(Length::ZERO, |l| l.top + l.height - start);
            self.st.empty = false;
            from = end;
        }
        self.st.previous = Some(para);
    }
}
