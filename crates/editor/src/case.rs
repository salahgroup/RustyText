//! Changing the case of the selected text, keeping formatting and marks in place.

use crate::para;
use crate::{Case, Op};
use rt_document::{OBJECT, Paragraph};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// Offsets where a letter becomes a capital in title and sentence case.
fn capitals(text: &str, case: Case) -> Vec<usize> {
    let first_letter = |(at, part): (usize, &str)| part.char_indices().find(|(_, c)| c.is_alphabetic()).map(|(i, _)| at + i);
    match case {
        Case::Title => text.split_word_bound_indices().filter_map(first_letter).collect(),
        Case::Sentence => text.split_sentence_bound_indices().filter_map(first_letter).collect(),
        _ => Vec::new(),
    }
}

fn convert(c: char, case: Case, capital: bool, out: &mut String) {
    let upper = match case {
        Case::Upper => true,
        Case::Lower => false,
        Case::Title | Case::Sentence => capital,
        Case::Toggle => c.is_lowercase(),
    };
    if c == OBJECT {
        out.push(c);
    } else if upper {
        out.extend(c.to_uppercase());
    } else {
        out.extend(c.to_lowercase());
    }
}

fn recase(p: &mut Paragraph, range: Range<usize>, case: Case) {
    let range = para::floor(&p.text, range.start)..para::floor(&p.text, range.end);
    let capitals = capitals(&p.text, case);
    let mut text = p.text[..range.start].to_owned();
    // New offset of each old character boundary.
    let mut moved = Vec::new();
    for (i, c) in p.text[range.clone()].char_indices() {
        moved.push((range.start + i, text.len()));
        convert(c, case, capitals.binary_search(&(range.start + i)).is_ok(), &mut text);
    }
    let new_end = text.len();
    text.push_str(&p.text[range.end..]);
    let map = |x: usize| {
        if x <= range.start {
            x
        } else if x >= range.end {
            x - range.end + new_end
        } else {
            moved.binary_search_by_key(&x, |m| m.0).ok().map_or(new_end, |i| moved[i].1)
        }
    };
    let mut start = 0;
    for run in &mut p.runs {
        let end = start + run.len;
        run.len = map(end).saturating_sub(map(start));
        start = end;
    }
    for m in &mut p.marks {
        m.range = map(m.range.start)..map(m.range.end);
    }
    p.text = text;
    p.normalize();
}

impl Op<'_> {
    pub(crate) fn change_case(&mut self, case: Case) {
        let caret = self.sel.is_caret();
        // Without a selection the word under the caret is changed.
        if caret && let Some(p) = self.current() {
            let word = para::word_at(&p.text, self.sel.head.offset);
            self.sel.anchor.offset = word.start;
            self.sel.head.offset = word.end;
        }
        let selected = self.selected();
        for (at, range) in &selected {
            let Some(p) = self.tx.para_mut(at) else { continue };
            let old = p.text.len();
            recase(p, range.clone(), case);
            let grown = p.text.len() as isize - old as isize;
            for end in [&mut self.sel.anchor, &mut self.sel.head] {
                if end.path == at.path && end.offset >= range.end {
                    end.offset = end.offset.saturating_add_signed(grown);
                }
            }
        }
    }
}
