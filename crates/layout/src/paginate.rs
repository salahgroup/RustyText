//! Pours the blocks of the document into columns and pages.

use crate::compat;
use crate::fields::PageContext;
use crate::floats::Float;
use crate::measure::Measurer;
use crate::notes::NoteBlock;
use crate::pages::{self, PageBuild};
use crate::types::ParaBox;
use rt_core::{Length, Point};
use rt_document::{Block, SectionStart, Step, Story};
use std::collections::HashMap;
use std::sync::Arc;
use web_time::Instant;

/// A document that would make more pages than this is cut.
pub(crate) const MAX_PAGES: usize = 20_000;

/// The column being filled.
#[derive(Clone)]
pub(crate) struct State {
    pub page: PageBuild,
    /// The page is still being filled.
    pub open: bool,
    pub columns: Vec<(Length, Length)>,
    pub column: usize,
    /// Top of the columns on this page.
    pub top: Length,
    pub y: Length,
    pub bottom: Length,
    /// Lowest point reached by the columns already filled.
    pub deepest: Length,
    pub previous: Option<Arc<ParaBox>>,
    /// Part of the last line that may hang below the foot of the column.
    pub overhang: Length,
    /// The pages being filled hold the endnotes.
    pub endnotes: bool,
    /// Nothing was put in this column yet.
    pub empty: bool,
    /// Space before a paragraph counts at the top: start of the document or after a manual break.
    pub keep_top_space: bool,
    pub floats: Vec<Float>,
    pub notes: Vec<NoteBlock>,
    /// Notes, or the end of a note, that did not fit on the previous page.
    pub carried: Vec<NoteBlock>,
}

/// What must be put back to lay blocks out a second time.
pub(crate) struct Snapshot {
    state: State,
    pages: usize,
    headings: usize,
}

/// Where the body stood when a page began.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Mark {
    pub block: usize,
    pub line: usize,
    pub number: u32,
    pub section: usize,
    pub keep_top_space: bool,
}

#[derive(Default)]
pub(crate) struct Paginated {
    pub pages: Vec<Arc<PageBuild>>,
    pub found: Found,
    pub marks: Vec<Option<Mark>>,
    /// False when time ran out: the pages stop before the one `marks` describes last.
    pub complete: bool,
}

/// The previous layout, and where the document differs from it.
pub(crate) struct Reuse<'m> {
    pub old: &'m Paginated,
    /// Body index in the new document of the last block that changed.
    pub last_changed: usize,
    /// Blocks added (or removed, when negative) by the change.
    pub shift: isize,
}

/// What the pages of a previous pass told.
#[derive(Default)]
pub(crate) struct Known {
    pub count: u32,
    pub bookmark_pages: HashMap<String, String>,
}

#[derive(Clone, Default)]
pub(crate) struct Found {
    /// Page index and place of each bookmark.
    pub bookmarks: HashMap<String, (usize, Point)>,
    pub bookmark_pages: HashMap<String, String>,
    /// Level, title and page index of each heading.
    pub outline: Vec<(u8, String, usize)>,
}

pub(crate) struct Pager<'m, 'a> {
    pub m: &'m mut Measurer<'a>,
    pub known: &'m Known,
    pub done: Vec<Arc<PageBuild>>,
    pub st: State,
    pub found: Found,
    /// For each page, where the text stood when it began, if pagination can start again there.
    pub marks: Vec<Option<Mark>>,
    /// Body block and line being placed, when a page beginning now could be resumed.
    pub cursor: Option<(usize, usize)>,
    pub reuse: Option<Reuse<'m>>,
    /// The page last opened as it was then, with the block and line it starts with.
    page_start: Option<(Snapshot, usize, usize)>,
    /// Balancing columns goes back and forth and cannot stop in the middle.
    balancing: bool,
    /// Old page index from which the rest of the previous layout holds again.
    pub rejoined: Option<usize>,
    /// When to stop, at the next page that can be resumed.
    pub deadline: Option<Instant>,
    pub paused: bool,
}

impl<'m, 'a> Pager<'m, 'a> {
    pub(crate) fn new(m: &'m mut Measurer<'a>, known: &'m Known) -> Self {
        let number = m.env.doc.sections.first().and_then(|s| s.page.number_start).unwrap_or(1);
        let context = base_context(known);
        let page = pages::new_page(m, 0, number, true, &context);
        let columns = m.env.doc.sections.first().map(|s| pages::columns(&s.page)).unwrap_or_default();
        let st = State {
            top: page.body.origin.y,
            y: page.body.origin.y,
            bottom: page.body.bottom(),
            deepest: page.body.origin.y,
            page,
            open: true,
            columns,
            column: 0,
            previous: None,
            endnotes: false,
            overhang: Length::ZERO,
            empty: true,
            keep_top_space: true,
            floats: Vec::new(),
            notes: Vec::new(),
            carried: Vec::new(),
        };
        let marks = Vec::new();
        Self {
            m,
            known,
            done: Vec::new(),
            st,
            found: Found::default(),
            marks,
            cursor: None,
            reuse: None,
            page_start: None,
            rejoined: None,
            deadline: None,
            paused: false,
            balancing: false,
        }
    }

    /// Pages of the document, laid out from the start or from the page `from` of the previous layout.
    pub(crate) fn run(mut self, from: Option<usize>) -> Paginated {
        let doc = self.m.env.doc;
        let resume = from.and_then(|page| self.resume(page));
        let mut first_block = 0;
        for (index, section) in doc.sections.iter().enumerate() {
            let end = first_block + section.blocks.len();
            let (skip, line) = match resume {
                Some((block, _)) if block >= end => {
                    first_block = end;
                    continue;
                }
                Some((block, line)) if block >= first_block => (block - first_block, line),
                _ => (0, 0),
            };
            if index > 0 && resume.is_none_or(|r| r.0 < first_block) {
                self.start_section(index);
            }
            let ends_even = match doc.sections.get(index + 1) {
                Some(next) => next.start == SectionStart::Continuous,
                None => compat::balances_at_end(doc),
            };
            if ends_even && self.st.columns.len() > 1 {
                self.balanced(&section.blocks, first_block);
            } else {
                self.blocks(section.blocks.get(skip..).unwrap_or_default(), first_block + skip, line);
            }
            if self.rejoined.is_some() {
                return self.splice();
            }
            if self.paused {
                return Paginated { pages: self.done, found: self.found, marks: self.marks, complete: false };
            }
            first_block = end;
        }
        self.cursor = None;
        self.endnotes();
        self.finish_page();
        // Notes left over need pages of their own.
        while !self.st.carried.is_empty() && self.done.len() < MAX_PAGES {
            self.next_page(false);
            self.finish_page();
        }
        Paginated { pages: self.done, found: self.found, marks: self.marks, complete: true }
    }

    /// Takes the pages before `page` as they were and opens that page again.
    fn resume(&mut self, page: usize) -> Option<(usize, usize)> {
        let old = self.reuse.as_ref()?.old;
        let mark = old.marks.get(page).copied().flatten()?;
        self.done = old.pages.get(..page)?.to_vec();
        self.marks = old.marks.get(..page)?.to_vec();
        self.found.outline = old.found.outline.iter().filter(|o| o.2 < page).cloned().collect();
        self.take_bookmarks(&old.found, |at| (at < page).then_some(at));
        self.open_page(mark.section, mark.number, false);
        self.st.keep_top_space = mark.keep_top_space;
        self.marks.push(Some(mark));
        Some((mark.block, mark.line))
    }

    /// Copies the bookmarks of the old pages that `moved` keeps.
    fn take_bookmarks(&mut self, old: &Found, moved: impl Fn(usize) -> Option<usize>) {
        for (name, &(page, point)) in &old.bookmarks {
            let Some(page) = moved(page) else { continue };
            self.found.bookmarks.insert(name.clone(), (page, point));
            if let Some(number) = old.bookmark_pages.get(name) {
                self.found.bookmark_pages.insert(name.clone(), number.clone());
            }
        }
    }

    /// Records where the page just opened starts, and whether the old pages fit again from here.
    fn mark_page(&mut self, keep_top_space: bool) {
        let mark = self.cursor.filter(|_| self.st.notes.is_empty()).map(|(block, line)| Mark {
            block,
            line,
            number: self.st.page.number,
            section: self.st.page.section,
            keep_top_space,
        });
        self.marks.resize(self.done.len(), None);
        self.marks.push(mark);
        self.page_start = self.cursor.filter(|_| self.balancing).map(|(block, line)| (self.snapshot(), block, line));
        // Only where the next step can take over; a page is already done, so every step advances.
        self.paused = mark.is_some() && !self.balancing && self.deadline.is_some_and(|d| Instant::now() >= d);
        let (Some(mark), Some(reuse)) = (mark, &self.reuse) else { return };
        if mark.block <= reuse.last_changed {
            return;
        }
        let wanted = Mark { block: mark.block.wrapping_add_signed(-reuse.shift), ..mark };
        self.rejoined = reuse.old.marks.iter().position(|m| *m == Some(wanted));
    }

    /// Appends the old pages from the one that starts where we are, with their block numbers moved.
    fn splice(mut self) -> Paginated {
        if let (Some(at), Some(reuse)) = (self.rejoined, self.reuse.take()) {
            let start = self.done.len();
            self.marks.truncate(start);
            for (page, mark) in reuse.old.pages.iter().zip(&reuse.old.marks).skip(at) {
                self.done.push(if reuse.shift == 0 { page.clone() } else { Arc::new(page.shifted(reuse.shift)) });
                self.marks.push(mark.map(|m| Mark { block: m.block.wrapping_add_signed(reuse.shift), ..m }));
            }
            let found = &reuse.old.found;
            let moved = |page: usize| (page >= at).then(|| page - at + start);
            self.found.outline.extend(found.outline.iter().filter_map(|o| Some((o.0, o.1.clone(), moved(o.2)?))));
            self.take_bookmarks(found, moved);
        }
        Paginated { pages: self.done, found: self.found, marks: self.marks, complete: true }
    }

    /// Places blocks, `first` being the body index of the first and `line` where to start in it.
    fn blocks(&mut self, blocks: &[Arc<Block>], first: usize, mut line: usize) {
        for (i, block) in blocks.iter().enumerate() {
            if self.done.len() >= MAX_PAGES || self.stopped() {
                return;
            }
            let path = [Step::Block(first + i)];
            match &**block {
                Block::Paragraph(_) => {
                    let following = blocks.get(i + 1..).unwrap_or_default();
                    self.paragraph(block, following, Story::Body, &path, std::mem::take(&mut line));
                }
                Block::Table(_) => {
                    self.cursor = None;
                    // Word starts a table on a new page when its first paragraph asks for one.
                    if compat::breaks_before(self.m.env.doc, block) && !self.page_is_empty() {
                        self.next_page(true);
                    }
                    self.table(block, &path);
                }
            }
        }
    }

    /// Columns of equal height on the last page of the section: the lowest limit under which the rest still fits.
    fn balanced(&mut self, blocks: &[Arc<Block>], first: usize) {
        // Balancing goes back and forth: no page of it can be a restart point.
        self.reuse = None;
        if self.stopped() {
            return;
        }
        let mut start = (self.snapshot(), 0, 0);
        (self.page_start, self.balancing) = (None, true);
        self.blocks(blocks, first, 0);
        if self.done.len() != start.0.pages {
            // Only a page that begins at a known place can be laid out again.
            let Some(opened) = self.page_start.take().filter(|o| o.0.pages == self.done.len() && o.1 >= first) else {
                self.balancing = false;
                return;
            };
            start = (opened.0, opened.1 - first, opened.2);
        }
        let (snapshot, block, line) = start;
        let rest = blocks.get(block..).unwrap_or_default();
        let bottom = snapshot.state.bottom;
        let (mut low, mut high) = (snapshot.state.y, bottom);
        while high - low > Length::pt(2.0) {
            let middle = low + (high - low) / 2;
            self.restore(&snapshot);
            self.st.bottom = middle;
            self.blocks(rest, first + block, line);
            if self.done.len() == snapshot.pages {
                high = middle;
            } else {
                low = middle;
            }
        }
        self.restore(&snapshot);
        self.st.bottom = high;
        self.blocks(rest, first + block, line);
        self.st.bottom = bottom;
        self.balancing = false;
    }

    /// True when nothing more should be placed in this pass.
    pub(crate) fn stopped(&self) -> bool {
        self.rejoined.is_some() || self.paused
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot { state: self.st.clone(), pages: self.done.len(), headings: self.found.outline.len() }
    }

    fn restore(&mut self, to: &Snapshot) {
        self.st = to.state.clone();
        self.done.truncate(to.pages);
        self.marks.truncate(to.pages + 1);
        self.found.outline.truncate(to.headings);
    }

    fn start_section(&mut self, index: usize) {
        self.cursor = None;
        let doc = self.m.env.doc;
        let Some(section) = doc.sections.get(index) else { return };
        let same_size = section.page.size == self.st.page.size;
        let start = match section.start {
            SectionStart::Continuous | SectionStart::NewColumn if !same_size => SectionStart::NewPage,
            start => start,
        };
        let columns = pages::columns(&section.page);
        match start {
            SectionStart::Continuous => {
                let y = self.st.deepest.max(self.st.y);
                (self.st.top, self.st.y, self.st.deepest) = (y, y, y);
                self.st.columns = columns;
                self.st.column = 0;
                self.st.page.section = index;
            }
            SectionStart::NewColumn if self.st.column + 1 < self.st.columns.len() => {
                self.next_column();
                // A column asked for by the document keeps the space above its first paragraph, except in Word.
                self.st.keep_top_space = !compat::word(self.m.env.doc);
                self.st.page.section = index;
            }
            _ => {
                self.finish_page();
                let mut number = section.page.number_start.unwrap_or_else(|| self.next_number());
                let wrong = match start {
                    SectionStart::EvenPage => number % 2 == 1,
                    SectionStart::OddPage => number % 2 == 0,
                    _ => false,
                };
                if wrong {
                    // A blank page keeps the parity.
                    self.open_page(index, number, false);
                    self.finish_page();
                    number = number.saturating_add(1);
                }
                self.open_page(index, number, true);
                self.st.keep_top_space = true;
            }
        }
    }

    fn next_number(&self) -> u32 {
        self.done.last().map_or(1, |p| p.number.saturating_add(1))
    }

    pub(crate) fn context(&self) -> PageContext<'m> {
        let sheet = (self.st.page.size, self.st.page.body);
        PageContext { number: self.st.page.number, format: Some(self.st.page.format), sheet, ..base_context(self.known) }
    }

    /// Endnotes of OpenDocument start a page of their own, without header nor columns.
    pub(crate) fn endnote_page(&mut self) {
        self.st.endnotes = true;
        if self.st.open {
            self.finish_page();
        }
        self.open_page(self.st.page.section, self.next_number(), false);
        self.st.keep_top_space = true;
        self.marks.resize(self.done.len(), None);
    }

    fn open_page(&mut self, section: usize, number: u32, first: bool) {
        let context = base_context(self.known);
        let (page, columns) = if self.st.endnotes {
            let page = pages::endnote_page(self.m.env.doc, section, number);
            let columns = vec![(page.body.origin.x, page.body.size.width)];
            (page, columns)
        } else {
            let columns = self.m.env.doc.sections.get(section).map(|s| pages::columns(&s.page)).unwrap_or_default();
            (pages::new_page(self.m, section, number, first, &context), columns)
        };
        let st = &mut self.st;
        (st.top, st.y, st.deepest, st.bottom) = (page.body.origin.y, page.body.origin.y, page.body.origin.y, page.body.bottom());
        st.page = page;
        st.open = true;
        st.columns = columns;
        st.column = 0;
        st.previous = None;
        st.empty = true;
        st.keep_top_space = false;
        st.floats.clear();
        self.take_carried();
    }

    fn finish_page(&mut self) {
        self.place_notes();
        let mut page = self.st.page.clone_without_items();
        page.items = std::mem::take(&mut self.st.page.items);
        self.done.push(Arc::new(page));
        self.st.open = false;
    }

    /// `keep_top_space`: the page follows a manual break.
    pub(crate) fn next_page(&mut self, keep_top_space: bool) {
        // Word drops the space above a paragraph even after a manual break.
        let keep_top_space = keep_top_space && !compat::word(self.m.env.doc);
        let section = self.st.page.section;
        let number = self.st.page.number.saturating_add(1);
        if self.st.open {
            self.finish_page();
        }
        self.open_page(section, number, false);
        self.st.keep_top_space = keep_top_space;
        self.mark_page(keep_top_space);
    }

    pub(crate) fn next_column(&mut self) {
        self.st.deepest = self.st.deepest.max(self.st.y);
        if self.st.column + 1 < self.st.columns.len() {
            self.st.column += 1;
            self.st.y = self.st.top;
            self.st.previous = None;
            self.st.empty = true;
            self.st.keep_top_space = false;
        } else {
            self.next_page(false);
        }
    }

    pub(crate) fn column(&self) -> (Length, Length) {
        self.st.columns.get(self.st.column).copied().unwrap_or((self.st.page.body.origin.x, self.st.page.body.size.width))
    }
}

fn base_context(known: &Known) -> PageContext<'_> {
    PageContext { count: known.count, bookmark_pages: Some(&known.bookmark_pages), ..PageContext::default() }
}
