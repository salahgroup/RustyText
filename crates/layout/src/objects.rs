//! What an editing interface asks of a layout beyond the caret: where each flow, cell and picture is on a page.

use crate::Layout;
use crate::place::Placed;
use crate::query::LineRef;
use rt_core::{Length, Point, Rect};
use rt_document::{Drawing, Position, Range, Step, Story};
use std::sync::Arc;

/// Room that the text of one flow takes on a page: a column, a cell, a header, a note or a frame.
#[derive(Clone, PartialEq, Debug)]
pub struct TextArea {
    pub story: Story,
    /// Path of the paragraph shown there.
    pub path: Vec<Step>,
    pub area: Rect,
    /// Height of the lines of this paragraph on the page.
    pub lines: (Length, Length),
}

impl Layout {
    /// Nearest place to a point among the lines of the flows `accept` keeps.
    pub fn hit_in(&self, page: usize, at: Point, accept: impl Fn(Story) -> bool) -> Option<Position> {
        let distance = |l: &LineRef<'_>| {
            let outside = !l.run.area.contains(at);
            let vertical = (l.top - at.y).max(at.y - l.bottom()).max(Length::ZERO);
            let (left, right) = l.extent();
            (outside, vertical, (left - at.x).max(at.x - right).max(Length::ZERO))
        };
        let line = self.page_lines(page).filter(|l| accept(l.run.story)).min_by_key(distance)?;
        Some(line.position(line.offset_at(at.x)))
    }

    /// The caret, looked for on `near` first and then ever farther: headers repeat, and long documents are long.
    pub fn caret_near(&self, at: &Position, near: usize) -> Option<(usize, Rect)> {
        let count = self.pages.len();
        let near = near.min(count.checked_sub(1)?);
        let around = (0..count).flat_map(|d| {
            let before = (d > 0).then(|| near.checked_sub(d)).flatten();
            [(near + d < count).then_some(near + d), before]
        });
        for page in around.flatten() {
            let found = self.page_lines(page).find(|l| {
                let line = l.line;
                l.run.story == at.story
                    && l.run.path == at.path
                    && at.offset >= line.start
                    && (at.offset < line.end || l.last_of_paragraph() && at.offset <= line.end)
            });
            if let Some(line) = found {
                return Some((page, Rect::new(line.x_of(at.offset), line.top, Length::ZERO, line.line.height)));
            }
        }
        // Hidden or deleted text has no line of its own.
        self.caret(at)
    }

    /// Areas of the selection that are on one page.
    pub fn selection_on(&self, range: &Range, page: usize) -> Vec<Rect> {
        let (from, to) = range.ordered();
        let mut out = Vec::new();
        if from.story == to.story && !range.is_caret() {
            for line in self.page_lines(page).filter(|l| l.run.story == from.story) {
                crate::query::highlight(&line, from, to, &mut out);
            }
        }
        out.into_iter().map(|(_, r)| r).collect()
    }

    /// Where each paragraph on a page is written.
    pub fn text_areas(&self, page: usize) -> Vec<TextArea> {
        let items = self.placed.get(page).map(|p| p.items.as_slice()).unwrap_or_default();
        items
            .iter()
            .filter_map(|item| {
                let Placed::Text(run) = item else { return None };
                let lines = run.para.lines.get(run.lines.clone())?;
                let (first, last) = (lines.first()?, lines.last()?);
                let lines = (run.at.y, run.at.y + last.top + last.height - first.top);
                Some(TextArea { story: run.story, path: run.path.clone(), area: run.area, lines })
            })
            .collect()
    }

    /// Pictures, shapes and frames of a page, the topmost last.
    pub fn drawings(&self, page: usize) -> Vec<(Rect, Arc<Drawing>)> {
        let items = self.placed.get(page).map(|p| p.items.as_slice()).unwrap_or_default();
        items
            .iter()
            .filter_map(|item| match item {
                Placed::Drawing { area, drawing, .. } => Some((*area, drawing.clone())),
                _ => None,
            })
            .collect()
    }

    /// Room between header and footer of a page, and the section it belongs to.
    pub fn body_area(&self, page: usize) -> Option<(Rect, usize)> {
        self.placed.get(page).map(|p| (p.body, p.section))
    }
}
