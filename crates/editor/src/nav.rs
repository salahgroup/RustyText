//! Caret movement and selection that do not depend on the lines on screen.

use crate::Editor;
use crate::access::{self, MAX_DEPTH};
use crate::para;
use crate::select::columns_of;
use rt_document::{CellMerge, Document, Position, Range, Step, Story};

/// A logical movement of the caret.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Motion {
    PreviousCharacter,
    NextCharacter,
    PreviousWord,
    NextWord,
    /// Start of the paragraph, or of the previous one when already there.
    PreviousParagraph,
    NextParagraph,
    ParagraphStart,
    ParagraphEnd,
    /// Start of the story.
    Start,
    End,
}

fn body_start(doc: &Document) -> Position {
    access::story_edge(doc, Story::Body, false).unwrap_or_else(|| Position::body(0, 0))
}

/// The nearest valid position, whatever `at` holds.
pub(crate) fn sanitize(doc: &Document, at: &Position) -> Position {
    let story = at.story;
    if let Some(p) = access::paragraph(doc, at)
        && !in_hidden_cell(doc, story, &at.path)
    {
        return Position { offset: para::snap(&p.text, at.offset), ..at.clone() };
    }
    if access::len(doc, story, &[]) == 0 {
        return body_start(doc);
    }
    let mut path = Vec::new();
    let mut steps = at.path.iter().take(2 * MAX_DEPTH + 1);
    loop {
        let n = access::len(doc, story, &path);
        let wanted = match steps.next() {
            Some(Step::Block(i)) => *i,
            _ => 0,
        };
        path.push(Step::Block(wanted.min(n.saturating_sub(1))));
        let Some(t) = access::table(doc, story, &path) else { break };
        let Some(Step::Cell { row, cell }) = steps.next() else { break };
        let mut row = (*row).min(t.rows.len().saturating_sub(1));
        let mut cell = (*cell).min(t.rows.get(row).map_or(0, |r| r.cells.len()).saturating_sub(1));
        // Go up from a hidden cell to the one that shows.
        let (column, _) = columns_of(t, row, cell);
        while row > 0 && t.rows.get(row).and_then(|r| r.cells.get(cell)).is_some_and(|c| c.merge == CellMerge::Continue) {
            row -= 1;
            let count = t.rows.get(row).map_or(0, |r| r.cells.len());
            cell = (0..count).find(|&c| columns_of(t, row, c).0 == column).unwrap_or(0);
        }
        path.push(Step::Cell { row, cell });
    }
    match access::edge_paragraph(doc, story, path, false) {
        Some(path) => {
            let mut out = Position { story, path, offset: 0 };
            out.offset = access::paragraph(doc, &out).map_or(0, |p| para::snap(&p.text, at.offset));
            out
        }
        None => body_start(doc),
    }
}

fn in_hidden_cell(doc: &Document, story: Story, path: &[Step]) -> bool {
    path.iter().enumerate().any(|(i, step)| {
        let Step::Cell { row, cell } = step else { return false };
        access::table(doc, story, &path[..i])
            .and_then(|t| t.rows.get(*row)?.cells.get(*cell))
            .is_some_and(|c| c.merge == CellMerge::Continue)
    })
}

fn motion(doc: &Document, from: &Position, to: Motion) -> Position {
    let Some(p) = access::paragraph(doc, from) else { return from.clone() };
    let story = from.story;
    let at = |offset| Position { offset, ..from.clone() };
    let neighbour = |back: bool, at_end: bool| {
        let path = access::step_paragraph(doc, story, &from.path, back)?;
        let mut out = Position { story, path, offset: 0 };
        if at_end {
            out.offset = access::paragraph(doc, &out)?.text.len();
        }
        Some(out)
    };
    let found = match to {
        Motion::PreviousCharacter if from.offset > 0 => Some(at(para::prev_grapheme(&p.text, from.offset))),
        Motion::PreviousCharacter => neighbour(true, true),
        Motion::NextCharacter if from.offset < p.text.len() => Some(at(para::next_grapheme(&p.text, from.offset))),
        Motion::NextCharacter => neighbour(false, false),
        Motion::PreviousWord if from.offset > 0 => Some(at(para::prev_word(&p.text, from.offset))),
        Motion::PreviousWord => neighbour(true, true),
        Motion::NextWord if from.offset < p.text.len() => Some(at(para::next_word(&p.text, from.offset))),
        Motion::NextWord => neighbour(false, false),
        Motion::PreviousParagraph if from.offset > 0 => Some(at(0)),
        Motion::PreviousParagraph => neighbour(true, false),
        Motion::NextParagraph => neighbour(false, false).or_else(|| Some(at(p.text.len()))),
        Motion::ParagraphStart => Some(at(0)),
        Motion::ParagraphEnd => Some(at(p.text.len())),
        Motion::Start => access::story_edge(doc, story, false),
        Motion::End => access::story_edge(doc, story, true),
    };
    found.unwrap_or_else(|| from.clone())
}

impl Editor {
    /// Sets the selection, bringing both ends into the document.
    pub fn select(&mut self, range: Range) {
        self.selection = range;
        self.pending = None;
        self.sanitize();
    }

    /// Moves the caret; `extend` keeps the anchor (Shift).
    pub fn move_to(&mut self, to: Motion, extend: bool) {
        self.sanitize();
        let r = &self.selection;
        // Left or right without Shift first closes the selection on that side.
        let head = if !extend && !r.is_caret() && to == Motion::PreviousCharacter {
            r.ordered().0.clone()
        } else if !extend && !r.is_caret() && to == Motion::NextCharacter {
            r.ordered().1.clone()
        } else {
            motion(&self.document, &r.head, to)
        };
        let anchor = if extend { r.anchor.clone() } else { head.clone() };
        self.select(Range { anchor, head });
    }

    /// Selects the cell, then on a second call the whole story.
    pub fn select_all(&mut self) {
        self.sanitize();
        let story = self.selection.head.story;
        let path = &self.selection.head.path;
        let doc = &self.document;
        for depth in (1..path.len()).rev().filter(|d| matches!(path[*d - 1], Step::Cell { .. })) {
            let prefix = &path[..depth];
            let edge = |back: bool| {
                let mut p = prefix.to_vec();
                p.push(Step::Block(if back { access::len(doc, story, prefix).saturating_sub(1) } else { 0 }));
                let path = access::edge_paragraph(doc, story, p, back)?;
                let mut out = Position { story, path, offset: 0 };
                if back {
                    out.offset = access::paragraph(doc, &out)?.text.len();
                }
                Some(out)
            };
            if let (Some(anchor), Some(head)) = (edge(false), edge(true)) {
                let cell = Range { anchor, head };
                if self.selection.ordered() != cell.ordered() {
                    return self.select(cell);
                }
            }
        }
        if let (Some(anchor), Some(head)) = (access::story_edge(doc, story, false), access::story_edge(doc, story, true)) {
            self.select(Range { anchor, head });
        }
    }

    /// Double click: the word around `at`.
    pub fn select_word(&mut self, at: &Position) {
        let at = sanitize(&self.document, at);
        let range = access::paragraph(&self.document, &at).map_or(0..0, |p| para::word_at(&p.text, at.offset));
        self.select(Range { anchor: Position { offset: range.start, ..at.clone() }, head: Position { offset: range.end, ..at } });
    }

    /// Triple click: the paragraph around `at`.
    pub fn select_paragraph(&mut self, at: &Position) {
        let at = sanitize(&self.document, at);
        let len = access::paragraph(&self.document, &at).map_or(0, |p| p.text.len());
        self.select(Range { anchor: Position { offset: 0, ..at.clone() }, head: Position { offset: len, ..at } });
    }
}
