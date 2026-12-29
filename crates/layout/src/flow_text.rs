//! Puts the lines of a paragraph into columns: widows, orphans, kept paragraphs, drawings.

use crate::floats::{self, Frames};
use crate::measure::Measured;
use crate::paginate::Pager;
use crate::place::{self, Placed, TextRun};
use crate::text::{Slot, Values};
use crate::types::{Break, LineBox, ParaBox};
use crate::units::{border_room, gap, joined};
use rt_core::{Length, Point, Rect};
use rt_document::{Anchor, Block, Inline, MarkKind, NoteKind, Paragraph, Restart, Step, Story};
use std::sync::Arc;

/// Kept paragraphs looked at to see whether a chain fits.
const MAX_CHAIN: usize = 50;

impl Pager<'_, '_> {
    pub(crate) fn paragraph(&mut self, block: &Arc<Block>, following: &[Arc<Block>], story: Story, path: &[Step], start: usize) {
        let Block::Paragraph(p) = &**block else { return };
        let body = match (story, path) {
            (Story::Body, [Step::Block(index)]) => Some(*index),
            _ => None,
        };
        if body.is_some_and(|index| crate::compat::section_mark(self.m.env.doc, index, p)) {
            self.flat(block, story, path, p);
            return;
        }
        let mut from = start;
        let mut boxed: Option<Arc<ParaBox>> = if start > 0 { self.measure(block, p) } else { None };
        // Lines broken around a drawing cannot be found again from the next page alone.
        let mut narrowed = false;
        let mut turns = 0;
        // A column break that opens a paragraph of Word moves the whole of it, space above included.
        let mut moved = false;
        // Each turn places lines or moves to the next column, where at least one line is placed.
        while turns < 10_000 {
            turns += 1;
            if self.stopped() {
                return;
            }
            self.cursor = body.filter(|_| !(from > 0 && narrowed)).map(|b| (b, from));
            if from == 0 {
                boxed = self.measure(block, p);
                if boxed.as_ref().is_some_and(|b| b.break_before) && !self.page_is_empty() {
                    self.next_page(true);
                    continue;
                }
            }
            let Some(mut para) = boxed.clone() else { return };
            if from == 0 && para.lines.len() > 1 && opens_with_column_break(p) && crate::compat::docx(self.m.env.doc) {
                self.flat(block, story, path, p);
                self.next_column();
                boxed = self.measure(block, p);
                (from, moved) = (1, true);
                continue;
            }
            let undo = (self.st.page.items.len(), self.st.floats.len());
            if from == 0 && !self.floats(p, &para) {
                self.undo(undo);
                self.next_column();
                continue;
            }
            let space = if moved && from == 1 { para.space_before } else { self.space_above(&para, from) };
            let top = self.st.y + space;
            if from == 0 && !self.st.floats.is_empty() {
                let plain = para.clone();
                para = self.around_floats(p, para, top);
                narrowed = !Arc::ptr_eq(&plain, &para);
                boxed = Some(para.clone());
            }
            if from == 0 && !self.st.empty && self.chain_moves(&para, following, space) {
                self.undo(undo);
                self.next_column();
                continue;
            }
            let fit = self.fitting(&para, from, top);
            let count = self.controlled(&para, from, fit);
            if count == 0 && !self.st.empty {
                self.undo(undo);
                self.next_column();
                continue;
            }
            let count = count.max(1).min(para.lines.len() - from.min(para.lines.len()));
            let after = self.put(&para, from..from + count, top, story, path, p);
            from += count;
            let more = from < para.lines.len();
            // A page opened below starts with the rest of this paragraph, or with the next block.
            self.cursor = body.filter(|_| !(more && narrowed)).map(|b| if more { (b, from) } else { (b + 1, 0) });
            if let Some(kind) = after
                && from + 1 == para.lines.len()
                && para.lines.get(from).is_some_and(|l| l.start >= p.text.len())
            {
                self.cursor = None;
                self.end_on_break(kind, &para, story, path, p);
                return;
            }
            match after {
                Some(Break::Page) => self.next_page(true),
                Some(Break::Column) => {
                    self.next_column();
                    self.st.keep_top_space = !crate::compat::word(self.m.env.doc);
                }
                None if more => self.next_column(),
                None => {}
            }
            if !more {
                return;
            }
        }
    }

    /// Puts an empty paragraph without giving it room; its line stays so that the caret keeps its place.
    fn flat(&mut self, block: &Arc<Block>, story: Story, path: &[Step], p: &Paragraph) {
        let Some(para) = self.measure(block, p) else { return };
        let before = (self.st.y, self.st.empty, self.st.deepest, self.st.previous.clone());
        self.put(&para, 0..para.lines.len().min(1), self.st.y, story, path, p);
        (self.st.y, self.st.empty, self.st.deepest, self.st.previous) = before;
    }

    /// A break that ends a paragraph leaves no empty line after it: the paragraph mark takes no room.
    fn end_on_break(&mut self, kind: Break, para: &Arc<ParaBox>, story: Story, path: &[Step], p: &Paragraph) {
        match kind {
            Break::Page => self.next_page(true),
            Break::Column => {
                self.next_column();
                self.st.keep_top_space = !crate::compat::word(self.m.env.doc);
            }
        }
        let top = self.st.y;
        self.put(para, para.lines.len() - 1..para.lines.len(), top, story, path, p);
        (self.st.y, self.st.empty, self.st.previous) = (top, true, None);
    }

    fn measure(&mut self, block: &Arc<Block>, p: &Paragraph) -> Option<Arc<ParaBox>> {
        let width = self.column().1;
        let context = self.context();
        let per_page =
            self.m.env.doc.settings.footnotes.restart == Restart::EachPage && p.inlines.iter().any(|i| matches!(i, Inline::Note(_)));
        if per_page {
            let mut values: Values = self.m.values(p, &context);
            self.number_per_page(p, &mut values);
            return self.m.para_with(block, width, values);
        }
        match self.m.block(block, width, &context, 0) {
            Measured::Para(para) => Some(para),
            Measured::Table(_) => None,
        }
    }

    /// Footnote numbers that start again on each page follow those already on it.
    fn number_per_page(&self, p: &Paragraph, values: &mut Values) {
        let doc = self.m.env.doc;
        let settings = &doc.settings.footnotes;
        let mut next = settings.start.saturating_add(u32::try_from(self.st.notes.len()).unwrap_or(0));
        for (inline, value) in p.inlines.iter().zip(&mut values.inlines) {
            let Inline::Note(id) = inline else { continue };
            if doc.notes.get(id).is_some_and(|n| n.kind == NoteKind::Footnote && n.custom.is_none()) {
                *value = Some(settings.format.write(next));
                next = next.saturating_add(1);
            }
        }
    }

    pub(crate) fn page_is_empty(&self) -> bool {
        self.st.empty && self.st.column == 0 && self.st.top == self.st.page.body.origin.y
    }

    fn undo(&mut self, (items, floats): (usize, usize)) {
        self.st.page.items.truncate(items);
        self.st.floats.truncate(floats);
    }

    fn space_above(&self, para: &ParaBox, from: usize) -> Length {
        // A line holding only a break is how a paragraph asks to start on a new column or page: what follows it
        // is the start of that paragraph, with its space above.
        let after_break = from == 1 && para.lines.first().is_some_and(|l| l.after.is_some() && l.runs.is_empty());
        if after_break && self.st.empty && self.st.keep_top_space {
            para.space_before + border_room(para.borders.top)
        } else if from > 0 {
            Length::ZERO
        } else if self.st.empty {
            let space = if self.st.keep_top_space { para.space_before } else { Length::ZERO };
            space + border_room(para.borders.top)
        } else {
            gap(self.st.previous.as_deref(), Some(para))
        }
    }

    /// Adds the floating drawings anchored in the paragraph; false when one must take it to the next column.
    fn floats(&mut self, p: &Paragraph, para: &ParaBox) -> bool {
        let drawings: Vec<_> = para.lines.iter().flat_map(|l| l.anchored.iter().map(|a| a.1.clone())).collect();
        if drawings.is_empty() || p.inlines.is_empty() {
            return true;
        }
        let page = &self.st.page;
        let frames = Frames {
            page: page.size,
            margin: page.body,
            column: self.column(),
            paragraph: self.st.y + self.space_above(para, 0),
            even_page: page.number % 2 == 0,
        };
        let context = self.context();
        let mut drawings: Vec<_> = drawings.into_iter().map(|d| place::grown(self.m, d, &context)).collect();
        drawings.sort_by_key(|d| match d.anchor {
            Anchor::Floating { z, .. } => z,
            Anchor::Inline => 0,
        });
        for drawing in drawings {
            let Some((area, float, behind)) = floats::locate(&drawing, &frames) else { continue };
            let too_low =
                floats::follows_text(&drawing) && area.bottom() > self.st.bottom && area.size.height <= self.st.bottom - self.st.top;
            if too_low && !self.st.empty {
                return false;
            }
            self.st.floats.push(float);
            place::drawing_at(self.m, &mut self.st.page.items, &drawing, area, behind, &context, 0);
        }
        true
    }

    /// Breaks the paragraph again when a drawing narrows one of its lines.
    fn around_floats(&mut self, p: &Paragraph, para: Arc<ParaBox>, top: Length) -> Arc<ParaBox> {
        let column = self.column();
        let floats = self.st.floats.clone();
        let height = para.height();
        let free = Some(Slot { left: Length::ZERO, right: column.1, skip: Length::ZERO });
        let at = |l: &LineBox| floats::slot(&floats, top + l.top, l.height, column, None, false);
        let touched = para.lines.iter().any(|l| at(l) != free);
        // A line pushed down can reach a drawing the plain lines did not.
        let near = floats.iter().any(|f| f.area.bottom() > top && f.area.origin.y < top + height * 2);
        if !touched && !near {
            return para;
        }
        let context = self.context();
        let values = self.m.values(p, &context);
        let rtl = self.m.env.doc.para_format(p).right_to_left;
        let slots = move |y: Length, height: Length, after| floats::slot(&floats, top + y, height, column, after, rtl);
        Arc::new(self.m.paragraph(p, column.1, Some(&values), Some(&slots)))
    }

    /// True when a chain of kept paragraphs would be cut here but holds in an empty column.
    fn chain_moves(&mut self, para: &ParaBox, following: &[Arc<Block>], space: Length) -> bool {
        if !para.keep_next || self.st.previous.as_ref().is_some_and(|p| p.keep_next) {
            return false;
        }
        let width = self.column().1;
        let context = self.context();
        let mut height = space + para.height();
        // Footnotes of the lines kept together take room at the foot of the same page.
        let mut notes: Vec<_> = para.lines.iter().flat_map(|l| l.notes.iter().copied()).collect();
        let mut last = Arc::new(para.clone());
        for block in following.iter().take(MAX_CHAIN) {
            match self.m.block(block, width, &context, 0) {
                Measured::Para(next) => {
                    height += gap(Some(&last), Some(&next));
                    let lines = next.lines.len();
                    // What the next paragraph must show under the chain.
                    let least = if next.keep_next || next.keep_together || lines < next.orphans + next.widows {
                        lines
                    } else {
                        next.orphans.max(1)
                    };
                    height += next.lines.get(least.saturating_sub(1)).map_or(Length::ZERO, |l| l.top + l.height);
                    notes.extend(next.lines.iter().take(least).flat_map(|l| l.notes.iter().copied()));
                    if !next.keep_next {
                        break;
                    }
                    last = next;
                }
                Measured::Table(table) => {
                    let rows = table.header_rows + 1;
                    height += table.rows.iter().take(rows).map(|r| r.height).sum();
                    break;
                }
            }
        }
        height += self.notes_room(&notes);
        let column = self.st.bottom - self.st.top;
        height > self.st.bottom - self.st.y && height <= column
    }

    /// Number of lines from `from` that fit under `top`, notes included.
    fn fitting(&mut self, para: &ParaBox, from: usize, top: Length) -> usize {
        let start = para.lines.get(from).map_or(Length::ZERO, |l| l.top);
        let mut notes = Vec::new();
        let mut count = 0;
        for line in para.lines.iter().skip(from) {
            notes.extend_from_slice(&line.notes);
            let below = if count + from + 1 == para.lines.len() { border_room(para.borders.bottom) } else { Length::ZERO };
            let need = top + line.top - start + line.height - line.overhang + below + self.notes_room(&notes);
            if need > self.st.bottom + Length::pt(0.05) {
                break;
            }
            count += 1;
            if line.after.is_some() {
                break;
            }
        }
        count
    }

    /// Applies "keep together", orphans and widows to the number of lines that fit.
    fn controlled(&self, para: &ParaBox, from: usize, fit: usize) -> usize {
        let left = para.lines.len() - from.min(para.lines.len());
        let forced = para.lines.iter().skip(from).take(fit).any(|l| l.after.is_some());
        if fit >= left || forced {
            return fit;
        }
        // A paragraph longer than a column is cut anyway.
        let fresh = self.st.empty;
        if para.keep_together && from == 0 && !fresh {
            return 0;
        }
        let mut count = fit;
        if para.widows > 0 && left - count < para.widows {
            count = left.saturating_sub(para.widows);
        }
        if from == 0 && count < para.orphans {
            count = 0;
        }
        if count == 0 && fresh { fit } else { count }
    }

    fn put(
        &mut self,
        para: &Arc<ParaBox>,
        lines: std::ops::Range<usize>,
        top: Length,
        story: Story,
        path: &[Step],
        p: &Paragraph,
    ) -> Option<Break> {
        let column = self.column();
        let shown = para.lines.get(lines.clone()).unwrap_or_default();
        let (Some(first), Some(last)) = (shown.first(), shown.last()) else { return None };
        let height = last.top + last.height - first.top;
        let shared_above = lines.start == 0 && !self.st.empty && self.st.previous.as_deref().is_some_and(|a| joined(a, para));
        let area = Rect::new(column.0, self.st.top, column.1, self.st.page.body.bottom() - self.st.top);
        let run = TextRun {
            at: Point::new(column.0, top),
            para: para.clone(),
            lines: lines.clone(),
            story,
            path: path.to_vec(),
            area,
            edges: (lines.start == 0 && !shared_above, lines.end == para.lines.len()),
        };
        // The bottom border of the previous paragraph is dropped when both share one box.
        if shared_above && let Some(Placed::Text(before)) = self.st.page.items.iter_mut().rev().find(|i| matches!(i, Placed::Text(_))) {
            before.edges.1 = false;
        }
        let notes: Vec<_> = shown.iter().flat_map(|l| l.notes.iter().copied()).collect();
        let after = last.after;
        self.record(para, lines.start, p, shown, Point::new(column.0, top));
        let context = self.context();
        place::lines(self.m, &mut self.st.page.items, run, &context);
        self.st.y = top + height;
        self.st.overhang = last.overhang;
        self.st.previous = Some(para.clone());
        self.st.empty = false;
        self.add_notes(&notes);
        after
    }

    /// Notes where headings and bookmarks landed.
    fn record(&mut self, para: &ParaBox, from: usize, p: &Paragraph, lines: &[LineBox], at: Point) {
        let page = self.done.len();
        if from == 0
            && let Some((level, title)) = &para.heading
        {
            self.found.outline.push((*level, title.clone(), page));
        }
        for mark in &p.marks {
            let MarkKind::Bookmark { name } = &mark.kind else { continue };
            let start = mark.range.start;
            let line = lines.iter().find(|l| start >= l.start && (start < l.end || l.end == p.text.len()));
            if let (Some(line), Some(first)) = (line, lines.first()) {
                self.found.bookmarks.insert(name.clone(), (page, Point::new(at.x, at.y + line.top - first.top)));
                let number = self.st.page.format.write(self.st.page.number);
                self.found.bookmark_pages.insert(name.clone(), number);
            }
        }
    }
}

fn opens_with_column_break(p: &Paragraph) -> bool {
    p.text.starts_with(rt_document::OBJECT) && matches!(p.inlines.first(), Some(Inline::ColumnBreak))
}
