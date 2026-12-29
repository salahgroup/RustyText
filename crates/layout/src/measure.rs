//! Measured blocks, kept from one layout to the next: an untouched block is recognised by its `Arc`.

use crate::context::TextEnv;
use crate::fields::{self, PageContext, Used};
use crate::numbering::{MAX_DEPTH, Numbers};
use crate::table::{self, TableBox};
use crate::text::{self, ParaRequest, Slots, Values};
use crate::types::ParaBox;
use rt_core::Length;
use rt_document::{Block, LineSpacing, Paragraph};
use rustc_hash::FxHashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

#[derive(Clone)]
pub(crate) enum Measured {
    Para(Arc<ParaBox>),
    Table(Arc<TableBox>),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    block: usize,
    width: Length,
    values: u64,
}

struct Entry {
    /// Keeps the address of the block from being used again.
    _block: Arc<Block>,
    values: Vec<Values>,
    measured: Measured,
    used: u64,
}

#[derive(Default)]
pub(crate) struct Cache {
    entries: FxHashMap<Key, Entry>,
    round: u64,
    swept: usize,
}

impl Cache {
    pub(crate) fn begin(&mut self) {
        self.round += 1;
    }

    /// Forgets what the last layout did not ask for; it must have covered the whole document.
    pub(crate) fn sweep(&mut self) {
        let round = self.round;
        self.entries.retain(|_, e| e.used == round);
        self.swept = self.entries.len();
    }

    /// After a partial layout: once the cache has grown, drops the blocks nobody else holds.
    pub(crate) fn trim(&mut self) {
        if self.entries.len() > self.swept + self.swept / 4 + 64 {
            self.entries.retain(|_, e| Arc::strong_count(&e._block) > 1);
            self.swept = self.entries.len();
        }
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
    }
}

pub(crate) struct Measurer<'a> {
    pub env: TextEnv<'a>,
    pub cache: &'a mut Cache,
    pub numbers: &'a Numbers,
    pub used: Used,
    /// Paragraphs shaped during this layout, for the tests of reuse.
    pub shaped: usize,
    /// Depth of frames inside frames being placed.
    pub nesting: usize,
}

impl Measurer<'_> {
    pub(crate) fn block(&mut self, block: &Arc<Block>, width: Length, page: &PageContext<'_>, depth: usize) -> Measured {
        // Most blocks are paragraphs with neither a number nor a field: nothing to work out for them.
        let plain = matches!(&**block, Block::Paragraph(p) if p.inlines.is_empty() && !self.numbers.labels.contains_key(&p.id));
        let mut values = Vec::new();
        let mut hash = 0;
        if !plain {
            self.collect(block, page, depth, &mut values);
            let mut hasher = DefaultHasher::new();
            for v in &values {
                v.inlines.hash(&mut hasher);
                v.label.as_ref().map(|l| &l.0).hash(&mut hasher);
            }
            hash = hasher.finish();
        }
        let key = Key { block: Arc::as_ptr(block) as usize, width, values: hash };
        let round = self.cache.round;
        if let Some(entry) = self.cache.entries.get_mut(&key)
            && entry.values == values
        {
            entry.used = round;
            return entry.measured.clone();
        }
        let measured = match &**block {
            Block::Paragraph(p) => Measured::Para(Arc::new(self.paragraph(p, width, values.first(), None))),
            Block::Table(t) => Measured::Table(Arc::new(table::measure(self, t, width, page, depth))),
        };
        self.cache.entries.insert(key, Entry { _block: block.clone(), values, measured: measured.clone(), used: round });
        measured
    }

    /// A paragraph whose values the caller chose, such as a note with its number.
    pub(crate) fn para_with(&mut self, block: &Arc<Block>, width: Length, values: Values) -> Option<Arc<ParaBox>> {
        let p = block.as_paragraph()?;
        let mut hasher = DefaultHasher::new();
        values.inlines.hash(&mut hasher);
        // Never equal to the key of the same block measured by `block`.
        values.label.as_ref().map(|l| &l.0).hash(&mut hasher);
        1u8.hash(&mut hasher);
        let key = Key { block: Arc::as_ptr(block) as usize, width, values: hasher.finish() };
        let round = self.cache.round;
        if let Some(entry) = self.cache.entries.get_mut(&key)
            && entry.values.first() == Some(&values)
        {
            entry.used = round;
            let Measured::Para(para) = &entry.measured else { return None };
            return Some(para.clone());
        }
        let para = Arc::new(self.paragraph(p, width, Some(&values), None));
        let measured = Measured::Para(para.clone());
        self.cache.entries.insert(key, Entry { _block: block.clone(), values: vec![values], measured, used: round });
        Some(para)
    }

    /// Values of every paragraph inside a block: what its measure depends on.
    fn collect(&mut self, block: &Block, page: &PageContext<'_>, depth: usize, out: &mut Vec<Values>) {
        match block {
            Block::Paragraph(p) => out.push(self.values(p, page)),
            Block::Table(t) if depth < MAX_DEPTH => {
                for cell in t.rows.iter().flat_map(|r| &r.cells) {
                    cell.blocks.iter().for_each(|b| self.collect(b, page, depth + 1, out));
                }
            }
            Block::Table(_) => {}
        }
    }

    pub(crate) fn values(&mut self, p: &Paragraph, page: &PageContext<'_>) -> Values {
        // Most paragraphs have neither a number nor a field.
        if p.inlines.is_empty() && !self.numbers.labels.contains_key(&p.id) {
            return Values::default();
        }
        fields::values(self.env.doc, self.env.options, self.numbers, page, p, &mut self.used)
    }

    /// Lays a paragraph out without the cache, around the room left by `slots`.
    pub(crate) fn paragraph(&mut self, p: &Paragraph, width: Length, values: Option<&Values>, slots: Option<&Slots<'_>>) -> ParaBox {
        self.shaped += 1;
        let empty = Values::default();
        let request = ParaRequest { paragraph: p, width, values: values.unwrap_or(&empty), slots };
        text::layout_paragraph(&mut self.env, &request)
    }

    /// Height of one line of text with no formatting of its own, as in an empty paragraph.
    pub(crate) fn default_line_height(&mut self, width: Length) -> Length {
        let mut p = Paragraph::default();
        p.props.line_spacing = Some(LineSpacing::Proportional(1.0));
        let request = ParaRequest { paragraph: &p, width, values: &Values::default(), slots: None };
        text::layout_paragraph(&mut self.env, &request).height()
    }

    pub(crate) fn widths(&mut self, p: &Paragraph, page: &PageContext<'_>) -> (Length, Length) {
        let values = self.values(p, page);
        let request = ParaRequest { paragraph: p, width: Length::inches(100.0), values: &values, slots: None };
        text::paragraph_widths(&mut self.env, &request)
    }
}
