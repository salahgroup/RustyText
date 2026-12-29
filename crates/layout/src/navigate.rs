//! Caret movement that depends on the lines on screen.

use crate::query::{LineRef, same_story};
use crate::{Layout, Move};
use rt_core::{Length, Point};
use rt_document::{Position, Step, Story};

impl Layout {
    /// `goal` is the horizontal place kept while going up and down; the new one is returned.
    pub fn go(&self, from: &Position, to: Move, goal: Option<Length>) -> Option<(Position, Length)> {
        let here = self.line_of(from)?;
        let x = goal.unwrap_or_else(|| here.x_of(from.offset));
        match to {
            Move::LineStart => Some(at(&here, here.line.start)),
            Move::LineEnd => Some(at(&here, line_end(&here))),
            Move::LineUp | Move::LineDown => {
                let next = self.neighbour(&here, from.story, to == Move::LineDown, x)?;
                Some((next.position(next.offset_at(x)), x))
            }
            Move::PageUp | Move::PageDown => {
                let last = self.pages.len().checked_sub(1)?;
                let page = if to == Move::PageUp { here.page.saturating_sub(1) } else { (here.page + 1).min(last) };
                let target = self.hit(page, Point::new(x, here.top + here.line.height / 2))?;
                Some((target, x))
            }
        }
    }

    /// The line above or below, staying in the same column or cell while it has one.
    fn neighbour<'a>(&'a self, here: &LineRef<'a>, story: Story, down: bool, x: Length) -> Option<LineRef<'a>> {
        let beyond = |l: &LineRef<'_>| {
            if down { l.top >= here.bottom() - Length::pt(0.5) } else { l.bottom() <= here.top + Length::pt(0.5) }
        };
        let gap = |l: &LineRef<'_>| if down { l.top - here.bottom() } else { here.top - l.bottom() };
        let across = |l: &LineRef<'_>| {
            let (left, right) = l.extent();
            (left - x).max(x - right).max(Length::ZERO)
        };
        let area = here.run.area;
        let overlaps = |l: &LineRef<'_>| l.run.area.origin.x < area.right() && area.origin.x < l.run.area.right();
        let in_cell = here.run.path.iter().any(|s| matches!(s, Step::Cell { .. }));
        let lines = |page| self.page_lines(page).filter(move |l| same_story(story, l));
        let nearest = lines(here.page)
            .filter(|l| beyond(l) && overlaps(l))
            // Lines of one row of cells start at the same height: take the one under the caret.
            .min_by_key(|l| (gap(l).to_twips() / 40, across(l), gap(l)));
        if let Some(line) = nearest {
            return Some(line);
        }
        if !in_cell {
            // The next or previous column of this page.
            let column = lines(here.page).filter(|l| {
                let other = l.run.area.origin.x;
                if down { other >= area.right() } else { l.run.area.right() <= area.origin.x }
            });
            let pick = |l: &LineRef<'_>| {
                let columns = (l.run.area.origin.x - area.origin.x).abs();
                (columns, if down { l.top } else { -l.bottom() }, across(l))
            };
            if let Some(line) = column.min_by_key(pick) {
                return Some(line);
            }
        }
        let pages: Vec<usize> = if down { (here.page + 1..self.pages.len()).collect() } else { (0..here.page).rev().collect() };
        pages.into_iter().find_map(|page| {
            // A header is the same on every page: moving in it stays on its page.
            if matches!(story, Story::Header { .. } | Story::Footer { .. }) {
                return None;
            }
            lines(page).min_by_key(|l| (if down { l.top } else { -l.bottom() }, across(l)))
        })
    }
}

fn at(line: &LineRef<'_>, offset: usize) -> (Position, Length) {
    (line.position(offset), line.x_of(offset))
}

/// The end of a line that wraps is before its last character, or the caret would show on the next line.
fn line_end(line: &LineRef<'_>) -> usize {
    if line.last_of_paragraph() && line.line.after.is_none() {
        return line.line.end;
    }
    line.line.carets.iter().filter(|c| c.end() == line.line.end).map(|c| c.start()).next().unwrap_or(line.line.end)
}
