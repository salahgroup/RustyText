//! From a point to a position and back, on the lines of a layout.

use crate::Layout;
use crate::place::{Placed, TextRun};
use crate::types::LineBox;
use rt_core::{Length, Point, Rect};
use rt_document::{Position, Range, Step, Story};
use std::cmp::Ordering;

/// One line on a page.
#[derive(Clone, Copy)]
pub(crate) struct LineRef<'a> {
    pub page: usize,
    pub run: &'a TextRun,
    pub index: usize,
    pub line: &'a LineBox,
    pub top: Length,
}

impl<'a> LineRef<'a> {
    pub(crate) fn bottom(&self) -> Length {
        self.top + self.line.height
    }

    /// Left and right of the characters, or the place of the caret on an empty line.
    pub(crate) fn extent(&self) -> (Length, Length) {
        let x = self.run.at.x;
        match (self.line.carets.first(), self.line.carets.last()) {
            (Some(a), Some(b)) => (x + a.left(), x + b.right()),
            _ => (x + self.line.home, x + self.line.home),
        }
    }

    /// True for the last line of its paragraph.
    pub(crate) fn last_of_paragraph(&self) -> bool {
        self.index + 1 == self.run.para.lines.len()
    }

    pub(crate) fn position(&self, offset: usize) -> Position {
        Position { story: self.run.story, path: self.run.path.clone(), offset }
    }

    /// The offset nearest to a horizontal place of the page.
    pub(crate) fn offset_at(&self, x: Length) -> usize {
        let x = x - self.run.at.x;
        let distance = |c: &&crate::types::CaretBox| (c.left() - x).max(x - c.right()).max(Length::ZERO);
        let Some(found) = self.line.carets.iter().min_by_key(distance) else { return self.line.start };
        let left_half = x < found.left() + (found.right() - found.left()) / 2;
        let offset = if left_half != found.rtl { found.start() } else { found.end() };
        // The end of a wrapped line is the start of the next: stay before the last character.
        if offset >= self.line.end && !self.last_of_paragraph() && self.line.after.is_none() { found.start() } else { offset }
    }

    /// Horizontal place of the caret before the character at `offset`.
    pub(crate) fn x_of(&self, offset: usize) -> Length {
        let carets = &self.line.carets;
        let x = carets
            .iter()
            .find(|c| c.start() == offset)
            .map(|c| if c.rtl { c.right() } else { c.left() })
            .or_else(|| carets.iter().find(|c| c.end() == offset).map(|c| if c.rtl { c.left() } else { c.right() }))
            .or_else(|| carets.iter().find(|c| c.start() < offset && offset < c.end()).map(|c| c.left()))
            .unwrap_or(self.line.home);
        self.run.at.x + x
    }

    fn holds(&self, offset: usize) -> bool {
        let line = self.line;
        offset >= line.start && (offset < line.end || self.last_of_paragraph() && offset <= line.end)
    }
}

impl Layout {
    /// Lines of one page, in the order they were placed.
    pub(crate) fn page_lines(&self, page: usize) -> impl Iterator<Item = LineRef<'_>> {
        self.placed
            .get(page)
            .into_iter()
            .flat_map(|p| p.items.iter())
            .filter_map(|i| match i {
                Placed::Text(run) => Some(run),
                _ => None,
            })
            .flat_map(move |run| {
                let first = run.para.lines.get(run.lines.start).map_or(Length::ZERO, |l| l.top);
                run.lines.clone().filter_map(move |index| {
                    let line = run.para.lines.get(index)?;
                    Some(LineRef { page, run, index, line, top: run.at.y + line.top - first })
                })
            })
    }

    /// The line holding a position; a header repeated on each page is found on the first.
    pub(crate) fn line_of(&self, at: &Position) -> Option<LineRef<'_>> {
        let same = |l: &LineRef<'_>| l.run.story == at.story && l.run.path == at.path;
        let mut last = None;
        for page in 0..self.placed.len() {
            for line in self.page_lines(page).filter(same) {
                if line.holds(at.offset) {
                    return Some(line);
                }
                // Hidden or deleted text has no line: take the last one before it.
                if line.line.start <= at.offset || last.is_none() {
                    last = Some(line);
                }
            }
        }
        last
    }

    /// Nearest place to a point of a page; `None` only when there is no page.
    pub fn hit(&self, page: usize, at: Point) -> Option<Position> {
        let page = page.min(self.placed.len().checked_sub(1)?);
        let distance = |l: &LineRef<'_>| {
            let area = l.run.area;
            let outside = !area.contains(at);
            let vertical = (l.top - at.y).max(at.y - l.bottom()).max(Length::ZERO);
            let (left, right) = l.extent();
            let horizontal = (left - at.x).max(at.x - right).max(Length::ZERO);
            (outside, vertical, horizontal)
        };
        // A blank page has no line: the nearest page with one answers.
        let pages = (page..self.placed.len()).chain((0..page).rev());
        let line = pages.into_iter().find_map(|p| self.page_lines(p).min_by_key(distance))?;
        Some(line.position(line.offset_at(at.x)))
    }

    /// Page and area of the caret.
    pub fn caret(&self, at: &Position) -> Option<(usize, Rect)> {
        let line = self.line_of(at)?;
        Some((line.page, Rect::new(line.x_of(at.offset), line.top, Length::ZERO, line.line.height)))
    }

    /// Areas to highlight.
    pub fn selection(&self, range: &Range) -> Vec<(usize, Rect)> {
        let (from, to) = range.ordered();
        let mut out: Vec<(usize, Rect)> = Vec::new();
        if from.story != to.story || range.is_caret() {
            return out;
        }
        for page in 0..self.placed.len() {
            for line in self.page_lines(page).filter(|l| l.run.story == from.story) {
                highlight(&line, from, to, &mut out);
            }
        }
        out
    }
}

fn compare(path: &[Step], offset: usize, to: &Position) -> Ordering {
    path.cmp(&to.path[..]).then(offset.cmp(&to.offset))
}

pub(crate) fn highlight(line: &LineRef<'_>, from: &Position, to: &Position, out: &mut Vec<(usize, Rect)>) {
    let path = &line.run.path;
    if *path < from.path || *path > to.path {
        return;
    }
    let area = |left: Length, right: Length| Rect::new(left, line.top, right - left, line.line.height);
    let mut add = |rect: Rect| match out.last_mut() {
        Some((page, last)) if *page == line.page && last.origin.y == rect.origin.y && last.right() == rect.origin.x => {
            last.size.width += rect.size.width;
        }
        _ => out.push((line.page, rect)),
    };
    for c in &line.line.carets {
        if compare(path, c.end(), from) == Ordering::Greater && compare(path, c.start(), to) == Ordering::Less {
            add(area(line.run.at.x + c.left(), line.run.at.x + c.right()));
        }
    }
    // A selected paragraph break shows as a small block after the text.
    if line.last_of_paragraph() && compare(path, line.line.end, from) != Ordering::Less && *path < to.path {
        let x = line.x_of(line.line.end);
        add(area(x, x + line.line.height / 4));
    }
}

/// Which flow a position is in, to move inside it.
pub(crate) fn same_story(a: Story, line: &LineRef<'_>) -> bool {
    line.run.story == a
}
