use crate::{Block, CommentId, Document, NoteId, Paragraph};
use rt_core::NodeId;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::sync::Arc;

/// Which flow of text a position is in.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Story {
    Body,
    Header {
        section: usize,
        variant: HeaderVariant,
    },
    Footer {
        section: usize,
        variant: HeaderVariant,
    },
    Note(NoteId),
    Comment(CommentId),
    /// Text of a frame or shape; the id is the drawing's.
    Frame(NodeId),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum HeaderVariant {
    Default,
    First,
    Even,
}

/// Way to a paragraph from the top of its story. In [`Story::Body`], blocks of all sections are counted in one sequence.
pub type Path = Vec<Step>;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum Step {
    Block(usize),
    Cell { row: usize, cell: usize },
}

/// A place between two characters. `path` ends on a paragraph; `offset` is a byte offset in its text.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct Position {
    pub story: Story,
    pub path: Path,
    pub offset: usize,
}

/// `anchor` is where the selection began, `head` where the caret is.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Range {
    pub anchor: Position,
    pub head: Position,
}

impl Position {
    pub fn body(block: usize, offset: usize) -> Self {
        Self { story: Story::Body, path: vec![Step::Block(block)], offset }
    }

    /// Reading order; `None` between two stories.
    pub fn compare(&self, other: &Self) -> Option<Ordering> {
        (self.story == other.story).then(|| self.path.cmp(&other.path).then(self.offset.cmp(&other.offset)))
    }
}

impl Range {
    pub fn caret(at: Position) -> Self {
        Self { anchor: at.clone(), head: at }
    }
    pub fn is_caret(&self) -> bool {
        self.anchor == self.head
    }
    /// Both ends in reading order.
    pub fn ordered(&self) -> (&Position, &Position) {
        if self.anchor.compare(&self.head) == Some(Ordering::Greater) { (&self.head, &self.anchor) } else { (&self.anchor, &self.head) }
    }
}

impl Document {
    /// Section and index inside it of a body block counted across sections.
    pub fn locate(&self, block: usize) -> Option<(usize, usize)> {
        let mut left = block;
        for (i, section) in self.sections.iter().enumerate() {
            if left < section.blocks.len() {
                return Some((i, left));
            }
            left -= section.blocks.len();
        }
        None
    }

    /// Paragraph of the body or of a note, comment, header or footer. Frames are looked up by the editing crate.
    pub fn paragraph(&self, at: &Position) -> Option<&Paragraph> {
        let (first, rest) = at.path.split_first()?;
        let Step::Block(index) = *first else { return None };
        let blocks: &[Arc<Block>] = match at.story {
            Story::Body => {
                let (s, i) = self.locate(index)?;
                return descend(self.sections[s].blocks.get(i)?, rest);
            }
            Story::Header { section, variant } => self.sections.get(section)?.page.header.get(variant)?,
            Story::Footer { section, variant } => self.sections.get(section)?.page.footer.get(variant)?,
            Story::Note(id) => &self.notes.get(&id)?.blocks,
            Story::Comment(id) => &self.comments.get(&id)?.blocks,
            Story::Frame(_) => return None,
        };
        descend(blocks.get(index)?, rest)
    }
}

impl crate::HeaderFooter {
    pub fn get(&self, variant: HeaderVariant) -> Option<&Vec<Arc<Block>>> {
        match variant {
            HeaderVariant::Default => self.default.as_ref(),
            HeaderVariant::First => self.first.as_ref(),
            HeaderVariant::Even => self.even.as_ref(),
        }
    }
}

fn descend<'a>(block: &'a Block, path: &[Step]) -> Option<&'a Paragraph> {
    match (block, path) {
        (Block::Paragraph(p), []) => Some(p),
        (Block::Table(t), [Step::Cell { row, cell }, Step::Block(index), rest @ ..]) => {
            descend(t.rows.get(*row)?.cells.get(*cell)?.blocks.get(*index)?, rest)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Section, Table};
    use rt_core::Length;

    #[test]
    fn positions_reach_cells_and_later_sections() {
        let mut doc = Document::from_text("un\ndeux");
        doc.sections.push(Section {
            blocks: vec![Arc::new(Block::Table(Table::new(2, 2, Length::cm(10.0)))), Arc::new(Block::Paragraph(Paragraph::new("fin")))],
            ..Section::default()
        });
        assert_eq!(doc.paragraph(&Position::body(3, 0)).map(|p| p.text.as_str()), Some("fin"));
        let cell = Position { path: vec![Step::Block(2), Step::Cell { row: 1, cell: 1 }, Step::Block(0)], ..Position::body(0, 0) };
        assert_eq!(doc.paragraph(&cell).map(|p| p.text.as_str()), Some(""));
        assert!(doc.paragraph(&Position::body(2, 0)).is_none() && doc.paragraph(&Position::body(9, 0)).is_none());
        let range = Range { anchor: Position::body(3, 0), head: cell.clone() };
        assert_eq!(range.ordered(), (&cell, &Position::body(3, 0)));
    }
}
