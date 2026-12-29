//! What changed since the last layout, to paginate only around it.

use crate::fields::Used;
use crate::numbering::Numbers;
use crate::paginate::{Paginated, Reuse};
use rt_document::{Block, Document, Metadata, Note, NoteId, PageSetup, SectionStart};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Kept paragraphs look this far ahead: pages starting closer than that to a change are laid out again.
const LOOK_AHEAD: usize = 51;

/// The previous layout and the parts of the document it was made from.
pub(crate) struct Previous {
    blocks: Vec<Arc<Block>>,
    sections: Vec<(PageSetup, SectionStart, usize)>,
    notes: BTreeMap<NoteId, Arc<Note>>,
    meta: Metadata,
    pub numbers: Numbers,
    pub used: Used,
    pub result: Paginated,
}

/// Where to start again, and what of the old pages may be taken back.
pub(crate) struct Plan {
    /// Page to resume from.
    pub from: usize,
    pub last_changed: usize,
    pub shift: isize,
}

impl Previous {
    pub(crate) fn new(doc: &Document, numbers: Numbers, used: Used, result: Paginated) -> Self {
        Self {
            blocks: doc.sections.iter().flat_map(|s| s.blocks.iter().cloned()).collect(),
            sections: doc.sections.iter().map(|s| (s.page.clone(), s.start, s.blocks.len())).collect(),
            notes: doc.notes.clone(),
            meta: doc.meta.clone(),
            numbers,
            used,
            result,
        }
    }

    /// `None` when everything must be paginated again.
    pub(crate) fn plan(&self, doc: &Document, numbers: &Numbers) -> Option<Plan> {
        let same_notes =
            self.notes.len() == doc.notes.len() && self.notes.iter().zip(&doc.notes).all(|(a, b)| a.0 == b.0 && Arc::ptr_eq(a.1, b.1));
        if !same_notes || self.meta != doc.meta || self.sections.len() != doc.sections.len() {
            return None;
        }
        let mut resized = 0;
        for (old, new) in self.sections.iter().zip(&doc.sections) {
            if old.0 != new.page || old.1 != new.start {
                return None;
            }
            resized += usize::from(old.2 != new.blocks.len());
        }
        let blocks: Vec<&Arc<Block>> = doc.sections.iter().flat_map(|s| &s.blocks).collect();
        let same = |a: &Arc<Block>, b: &&Arc<Block>| Arc::ptr_eq(a, b);
        let first = self.blocks.iter().zip(&blocks).take_while(|(a, b)| same(a, b)).count();
        let shortest = self.blocks.len().min(blocks.len()) - first;
        let tail = self.blocks.iter().rev().zip(blocks.iter().rev()).take(shortest).take_while(|(a, b)| same(a, b)).count();
        // Blocks moving between two sections would shift the pages of both.
        if resized > 1 {
            return None;
        }
        let shift = isize::try_from(blocks.len()).ok()? - isize::try_from(self.blocks.len()).ok()?;
        let unchanged = first == blocks.len() && shift == 0 && *numbers == self.numbers;
        if !self.result.complete {
            // Go on where time ran out, or before the change; the pages after it were never all there.
            let from = if unchanged { self.result.pages.len() } else { self.restart(first) };
            return Some(Plan { from, last_changed: usize::MAX, shift });
        }
        let from = self.restart(first);
        // Numbers further on may have changed: then no old page after the change can be kept.
        let last_changed = if *numbers == self.numbers { (blocks.len() - tail).saturating_sub(1) } else { usize::MAX };
        Some(Plan { from, last_changed, shift })
    }

    /// Last page that starts far enough before the first changed block.
    fn restart(&self, first: usize) -> usize {
        self.result.marks.iter().rposition(|m| m.is_some_and(|m| m.block + LOOK_AHEAD < first)).unwrap_or(0)
    }

    pub(crate) fn reuse<'a>(&'a self, plan: &Plan) -> Reuse<'a> {
        Reuse { old: &self.result, last_changed: plan.last_changed, shift: plan.shift }
    }
}
