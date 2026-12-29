//! Read-only questions about the body text: paragraphs in order, counts and outline.

use rt_document::{Block, Document, Inline, OBJECT, Paragraph, Position, Step, Story};
use std::collections::HashMap;
use std::sync::Arc;
use unicode_segmentation::UnicodeSegmentation;

/// Nesting limit for tables in tables.
const MAX_DEPTH: usize = 32;

fn walk<'a>(block: &'a Block, path: &mut Vec<Step>, out: &mut Vec<(Vec<Step>, &'a Paragraph)>) {
    match block {
        Block::Paragraph(p) => out.push((path.clone(), p)),
        Block::Table(t) if path.len() < MAX_DEPTH => {
            for (row, r) in t.rows.iter().enumerate() {
                for (cell, c) in r.cells.iter().enumerate() {
                    for (i, b) in c.blocks.iter().enumerate() {
                        path.extend([Step::Cell { row, cell }, Step::Block(i)]);
                        walk(b, path, out);
                        path.truncate(path.len() - 2);
                    }
                }
            }
        }
        Block::Table(_) => {}
    }
}

/// Every body paragraph with its path, in reading order.
pub fn paragraphs(doc: &Document) -> Vec<(Vec<Step>, &Paragraph)> {
    let mut out = Vec::new();
    for (i, block) in body(doc).enumerate() {
        walk(block, &mut vec![Step::Block(i)], &mut out);
    }
    out
}

/// Top-level blocks of all sections.
pub fn body(doc: &Document) -> impl Iterator<Item = &Arc<Block>> {
    doc.sections.iter().flat_map(|s| &s.blocks)
}

/// Position in the body.
pub fn at(path: &[Step], offset: usize) -> Position {
    Position { story: Story::Body, path: path.to_vec(), offset }
}

/// Plain text of a copied fragment.
pub fn fragment_text(fragment: Option<Document>) -> String {
    fragment.map_or_else(String::new, |d| d.plain_text().replace(OBJECT, ""))
}

fn count(block: &Block) -> (usize, usize) {
    let mut found = Vec::new();
    walk(block, &mut vec![Step::Block(0)], &mut found);
    found.iter().fold((0, 0), |(words, chars), (_, p)| {
        let text = p.plain_text();
        (words + text.unicode_words().count(), chars + text.chars().count())
    })
}

/// Words and characters of the body. Blocks seen before are not counted again.
#[derive(Default)]
pub struct Counter {
    /// By address; keeping the block alive keeps the address its own.
    known: HashMap<usize, (Arc<Block>, (usize, usize))>,
}

impl Counter {
    pub fn count(&mut self, doc: &Document) -> (usize, usize) {
        let mut seen = HashMap::with_capacity(self.known.len());
        let mut total = (0, 0);
        for block in body(doc) {
            let key = Arc::as_ptr(block) as usize;
            let entry = self.known.remove(&key).unwrap_or_else(|| (block.clone(), count(block)));
            total = (total.0 + entry.1.0, total.1 + entry.1.1);
            seen.insert(key, entry);
        }
        self.known = seen;
        total
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Heading {
    pub level: u8,
    pub title: String,
    pub at: Position,
}

pub fn outline(doc: &Document) -> Vec<Heading> {
    paragraphs(doc)
        .into_iter()
        .filter_map(|(path, p)| {
            let level = doc.para_format(p).outline_level;
            let title = p.plain_text();
            (level > 0 && !title.trim().is_empty()).then(|| Heading { level, title, at: at(&path, 0) })
        })
        .collect()
}

/// Text of a note or comment body.
pub fn blocks_text(blocks: &[Arc<Block>]) -> String {
    let lines: Vec<String> = blocks.iter().filter_map(|b| b.as_paragraph()).map(Paragraph::plain_text).collect();
    lines.join("\n")
}

/// The note or field under the caret, used to describe it.
pub fn inline_before<'a>(doc: &'a Document, pos: &Position) -> Option<&'a Inline> {
    let p = doc.paragraph(pos)?;
    let offset = pos.offset.checked_sub(OBJECT.len_utf8())?;
    p.inlines.get(p.inline_index(offset)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counting_follows_changes() {
        let mut counter = Counter::default();
        let mut doc = Document::from_text("un deux, trois\nquatre");
        assert_eq!(counter.count(&doc).0, 4);
        doc.sections[0].blocks.remove(0);
        assert_eq!(counter.count(&doc), (1, 6));
        assert_eq!(counter.known.len(), 1);
    }
}
