//! Assembles a paragraph, keeping the invariants of text, runs, inlines and marks.

use rt_document::{CharProps, Inline, Mark, MarkKind, OBJECT, Paragraph, Revision, Run, StyleId};
use std::ops::Range;

#[derive(Default)]
pub(super) struct Builder {
    pub p: Paragraph,
    /// Tracked changes in force, outermost first.
    pub revisions: Vec<Revision>,
}

impl Builder {
    pub fn len(&self) -> usize {
        self.p.text.len()
    }

    fn run(&mut self, len: usize, style: Option<&StyleId>, props: &CharProps) {
        match self.p.runs.last_mut() {
            Some(last) if last.style.as_ref() == style && last.props == *props => last.len += len,
            _ => self.p.runs.push(Run { len, style: style.cloned(), props: props.clone() }),
        }
    }

    /// Adds a mark, joining it to an identical one that ends where it starts.
    pub fn mark(&mut self, range: Range<usize>, kind: MarkKind) {
        // Only the latest marks can touch; looking further would be quadratic.
        let recent = self.p.marks.iter_mut().rev().take(8);
        match recent.into_iter().find(|m| m.range.end == range.start && m.kind == kind) {
            Some(mark) => mark.range.end = range.end,
            None => self.p.marks.push(Mark { range, kind }),
        }
    }

    fn revise(&mut self, range: Range<usize>) {
        for i in 0..self.revisions.len() {
            let revision = self.revisions[i].clone();
            self.mark(range.clone(), MarkKind::Revision(revision));
        }
    }

    pub fn text(&mut self, text: &str, style: Option<&StyleId>, props: &CharProps) {
        if text.is_empty() {
            return;
        }
        let start = self.len();
        // The placeholder of inlines cannot also be a character of the text.
        self.p.text.extend(text.chars().map(|c| match c {
            OBJECT => '\u{FFFD}',
            '\n' | '\r' => ' ',
            c => c,
        }));
        self.run(self.len() - start, style, props);
        self.revise(start..self.len());
    }

    pub fn inline(&mut self, inline: Inline, style: Option<&StyleId>, props: &CharProps) {
        let start = self.len();
        self.p.text.push(OBJECT);
        self.p.inlines.push(inline);
        self.run(OBJECT.len_utf8(), style, props);
        self.revise(start..self.len());
    }

    /// Removes what was added after `len` bytes, when `inlines` objects were there.
    pub fn truncate(&mut self, len: usize, inlines: usize) {
        let mut extra = self.len().saturating_sub(len);
        self.p.text.truncate(len);
        self.p.inlines.truncate(inlines);
        while extra > 0 {
            let Some(last) = self.p.runs.last_mut() else { break };
            if last.len > extra {
                last.len -= extra;
                break;
            }
            extra -= last.len;
            self.p.runs.pop();
        }
        // Marks are pushed as they end, so those reaching past `len` are the latest ones.
        let from = self.recent_marks(len);
        let tail = self.p.marks.split_off(from);
        self.p.marks.extend(tail.into_iter().filter_map(|mut m| {
            let gone = m.range.start >= len && m.range.end > len;
            m.range = m.range.start.min(len)..m.range.end.min(len);
            (!gone).then_some(m)
        }));
    }

    /// Index from which marks may end after `at`, allowing for a few out of order.
    fn recent_marks(&self, at: usize) -> usize {
        let mut from = self.p.marks.len();
        let mut behind = 0;
        while from > 0 && behind < 16 {
            from -= 1;
            behind = if self.p.marks[from].range.end < at { behind + 1 } else { 0 };
        }
        from
    }

    /// Properties of the run holding byte `at`, searched from the end.
    pub fn props_at(&self, at: usize) -> Option<(Option<StyleId>, CharProps)> {
        let mut end = self.len();
        let found = self.p.runs.iter().rev().take_while(|_| at < self.len()).find(|run| {
            end -= run.len.min(end);
            end <= at
        });
        found.map(|run| (run.style.clone(), run.props.clone()))
    }

    /// Puts an inline at a byte position already behind the end. Costs what lies after `at`.
    pub fn insert_inline(&mut self, at: usize, inline: Inline) {
        if !self.p.text.is_char_boundary(at) {
            return;
        }
        let size = OBJECT.len_utf8();
        let after = self.p.text[at..].matches(OBJECT).count();
        let index = self.p.inlines.len().saturating_sub(after);
        let mut start = self.len();
        self.p.text.insert(at, OBJECT);
        self.p.inlines.insert(index, inline);
        match self.p.runs.iter_mut().rev().find(|run| {
            start -= run.len.min(start);
            start <= at
        }) {
            Some(run) => run.len += size,
            None => self.run(size, None, &CharProps::default()),
        }
        let from = self.recent_marks(at);
        for mark in self.p.marks.iter_mut().skip(from) {
            let shift = |v: usize| if v > at { v + size } else { v };
            mark.range = shift(mark.range.start)..shift(mark.range.end);
        }
    }

    pub fn finish(mut self) -> Paragraph {
        self.p.normalize();
        self.p
    }
}
