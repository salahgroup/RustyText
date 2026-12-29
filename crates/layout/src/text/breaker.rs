//! Cuts the clusters of a paragraph into lines: tabs, forced breaks, hyphenation, room around drawings.

use super::input::{Input, Obj};
use super::shape::{Kind, Shaped, graphemes};
use super::{Slot, Slots};
use crate::Hyphenator;
use crate::types::Break;
use rt_core::Length;
use rt_document::{Alignment, ParaFormat, TabAlign, TabLeader, TabStop};
use std::ops::Range;

/// A width this much over the room still fits: lengths are rounded glyph by glyph.
const TOLERANCE: Length = Length(Length::PER_POINT / 20);
/// Lines beyond this are dropped, so that a hostile paragraph cannot fill memory.
const MAX_LINES: usize = 100_000;

pub(super) struct Tab {
    pub cluster: usize,
    pub width: Length,
    pub leader: TabLeader,
}

pub(super) struct LineSpec {
    pub clusters: Range<usize>,
    pub tabs: Vec<Tab>,
    /// A hyphen is drawn after the last cluster.
    pub hyphen: bool,
    pub slot: Slot,
    /// Left of the first cluster and room up to the end indent, from the left of the column.
    pub origin: Length,
    pub room: Length,
    pub after: Option<Break>,
    /// The line ends the paragraph.
    pub last: bool,
    /// On the same row as the line before, on the other side of a drawing.
    pub beside: bool,
    /// A word had to be cut for want of room.
    pub emergency: bool,
}

pub(super) struct Breaking<'a> {
    pub input: &'a Input,
    pub shaped: &'a Shaped,
    pub format: &'a ParaFormat,
    pub width: Length,
    pub default_tab: Length,
    pub hyphen_width: &'a dyn Fn(usize) -> Length,
    pub hyphenator: Option<&'a Hyphenator>,
    /// Extra start inset of the first lines, beside a drop cap.
    pub drop: (usize, Length),
    pub slots: Option<&'a Slots<'a>>,
    /// Justified lines may narrow their spaces to keep one more word.
    pub shrink: bool,
}

/// Where a line that overflows may be cut.
#[derive(Clone, Copy)]
struct Cut {
    end: usize,
    hyphen: bool,
    tabs: usize,
}

impl Breaking<'_> {
    pub(super) fn lines(&self, line_height: &dyn Fn(usize) -> Length) -> Vec<LineSpec> {
        let count = self.shaped.clusters.len();
        let mut out: Vec<LineSpec> = Vec::new();
        let (mut at, mut top) = (self.first_cluster(), Length::ZERO);
        // Skip and height of the row being filled, its last piece, and the way gone down looking for room.
        let mut row: Option<(Length, Length)> = None;
        let (mut last, mut pushed) = (None, Length::ZERO);
        while out.len() < MAX_LINES {
            let height = line_height(at).max(Length::pt(1.0));
            let y = top + row.map_or(pushed, |r| r.0);
            let Some(slot) = self.slot(y, height, last) else {
                match row.take() {
                    Some((skip, filled)) => top += skip + filled,
                    None => pushed += height,
                }
                last = None;
                continue;
            };
            let mut line = self.line(at, out.len(), slot);
            last = Some(slot);
            // Better go on to the next piece than cut a word in a narrow one.
            if line.emergency && slot.right - slot.left < self.width {
                continue;
            }
            line.beside = row.is_some();
            line.slot.skip = if line.beside { Length::ZERO } else { pushed + slot.skip };
            let (skip, filled) = row.unwrap_or((line.slot.skip, Length::ZERO));
            row = Some((skip, filled.max(line_height(at))));
            pushed = Length::ZERO;
            at = line.clusters.end;
            let forced = self.ends_with_break(&line.clusters);
            let done = at >= count;
            out.push(line);
            // A forced break at the very end leaves an empty line for the caret.
            if done && !forced {
                break;
            }
            if forced && let Some((skip, filled)) = row.take() {
                top += skip + filled;
                last = None;
            }
        }
        if let Some(line) = out.last_mut() {
            line.last = true;
        }
        out
    }

    /// Clusters of a drop cap are not part of the lines.
    fn first_cluster(&self) -> usize {
        let chars = self.drop.0;
        self.shaped.clusters.iter().position(|c| c.chars.start >= chars).unwrap_or(self.shaped.clusters.len())
    }

    fn slot(&self, top: Length, height: Length, after: Option<Slot>) -> Option<Slot> {
        let full = Slot { left: Length::ZERO, right: self.width, skip: Length::ZERO };
        match self.slots {
            Some(slots) => slots(top, height, after),
            None => after.is_none().then_some(full),
        }
    }

    fn object(&self, cluster: usize) -> Option<&Obj> {
        match self.shaped.clusters.get(cluster)?.kind {
            Kind::Object(o) => self.input.objects.get(o),
            _ => None,
        }
    }

    fn ends_with_break(&self, line: &Range<usize>) -> bool {
        !line.is_empty() && matches!(self.object(line.end - 1), Some(Obj::LineBreak | Obj::PageBreak | Obj::ColumnBreak))
    }

    fn line(&self, start: usize, number: usize, slot: Slot) -> LineSpec {
        let f = self.format;
        let first = if number == 0 { f.indent_first } else { Length::ZERO };
        let drop = if self.drop.0 > 0 && number < self.drop_lines() { self.drop.1 } else { Length::ZERO };
        let (left_indent, right_indent) = if f.right_to_left { (f.indent_end, f.indent_start) } else { (f.indent_start, f.indent_end) };
        // In a right-to-left paragraph the first-line indent is on the right.
        let origin = slot.left + left_indent + drop + if f.right_to_left { Length::ZERO } else { first };
        let end = slot.right - right_indent - if f.right_to_left { first + drop } else { Length::ZERO };
        let room = (end - origin).max(Length::pt(1.0));
        let mut line = LineSpec {
            clusters: start..start,
            tabs: Vec::new(),
            hyphen: false,
            slot,
            origin,
            room,
            after: None,
            last: false,
            beside: false,
            emergency: false,
        };
        let mut x = Length::ZERO;
        let mut cut: Option<Cut> = None;
        let mut i = start;
        // Room of this line, wider once a word was let in by narrowing the spaces.
        let mut limit = room;
        while let Some(cluster) = self.shaped.clusters.get(i) {
            let mut advance = cluster.advance;
            let object = self.object(i);
            if matches!(object, Some(Obj::Tab)) {
                let tab = self.tab(i, x, first + drop, room);
                advance = tab.width;
                line.tabs.push(tab);
            }
            let hangs = cluster.kind == Kind::Space || matches!(object, Some(Obj::LineBreak | Obj::PageBreak | Obj::ColumnBreak));
            if !hangs
                && i > start
                && x + advance + cluster.at_end > limit + TOLERANCE
                && let Some(wider) = self.narrowed(start, i, x, room, cut, &line.tabs)
            {
                limit = wider;
            }
            if !hangs && i > start && x + advance + cluster.at_end > limit + TOLERANCE {
                let cut = self.hyphenate(start, i, x, room, cut, line.tabs.len()).or(cut);
                line.emergency = cut.is_none();
                let cut = cut.unwrap_or(Cut { end: self.emergency(start, i), hyphen: false, tabs: line.tabs.len() });
                line.clusters = start..cut.end;
                line.hyphen = cut.hyphen;
                line.tabs.truncate(cut.tabs);
                line.tabs.retain(|t| t.cluster < cut.end);
                return line;
            }
            x += advance;
            i += 1;
            line.clusters.end = i;
            match object {
                Some(Obj::LineBreak) => return line,
                Some(Obj::PageBreak) => line.after = Some(Break::Page),
                Some(Obj::ColumnBreak) => line.after = Some(Break::Column),
                Some(Obj::SoftHyphen) => {
                    if x + (self.hyphen_width)(i - 1) <= room + TOLERANCE {
                        cut = Some(Cut { end: i, hyphen: true, tabs: line.tabs.len() });
                    }
                    continue;
                }
                _ => {}
            }
            if line.after.is_some() {
                return line;
            }
            if cluster.break_after {
                cut = Some(Cut { end: i, hyphen: false, tabs: line.tabs.len() });
            }
        }
        line
    }

    /// The width of the line with the word that overflows at `over`, when Word would keep it: its spaces lose
    /// at most a fifth, and less than half of what they would gain without that word.
    fn narrowed(&self, start: usize, over: usize, x: Length, room: Length, cut: Option<Cut>, tabs: &[Tab]) -> Option<Length> {
        if !self.shrink || self.format.alignment != Alignment::Justify {
            return None;
        }
        let cut = cut.filter(|c| !c.hyphen)?;
        let clusters = &self.shaped.clusters;
        let mut end = over;
        let mut width = x;
        loop {
            let c = clusters.get(end)?;
            width += c.advance;
            let next_is_space = clusters.get(end + 1).is_none_or(|n| n.kind == Kind::Space);
            if c.break_after || next_is_space {
                width += c.at_end;
                break;
            }
            end += 1;
        }
        // Only the spaces after the last tab stretch or shrink.
        let from = tabs.last().map_or(start, |t| t.cluster + 1);
        let spaces = |to: usize| -> (i64, i64) {
            let found = clusters.get(from..to).unwrap_or_default().iter().filter(|c| c.kind == Kind::Space);
            found.fold((0, 0), |(n, w), c| (n + 1, w + c.advance.0))
        };
        let total = spaces(over).1;
        // The line as it would be without the word: up to the last break, its trailing spaces aside.
        let mut kept = cut.end;
        while kept > from && clusters.get(kept - 1).is_some_and(|c| c.kind == Kind::Space) {
            kept -= 1;
        }
        let after_kept: Length = clusters.get(kept..over).unwrap_or_default().iter().map(|c| c.advance).sum();
        let short = room - (x - after_kept);
        let inside = spaces(kept).1;
        if total <= 0 || short < Length::ZERO {
            return None;
        }
        let shrink = (width - room).0 as f64 / total as f64;
        let stretch = if inside > 0 { short.0 as f64 / inside as f64 } else { f64::INFINITY };
        (shrink <= 0.2 && shrink <= stretch / 2.0).then_some(width)
    }

    fn drop_lines(&self) -> usize {
        self.format.drop_cap.map_or(0, |d| usize::from(d.lines))
    }

    /// A word too long for the line is cut between two clusters.
    fn emergency(&self, start: usize, overflow: usize) -> usize {
        overflow.max(start + 1)
    }

    /// Cuts the word that overflows at the last hyphenation point that leaves room for the hyphen.
    fn hyphenate(&self, start: usize, over: usize, x_over: Length, room: Length, cut: Option<Cut>, tabs: usize) -> Option<Cut> {
        let hyphenator = self.hyphenator.filter(|_| self.format.hyphenate)?;
        let word_start = cut.map_or(start, |c| c.end);
        let clusters = &self.shaped.clusters;
        let letters = |i: usize| -> Option<String> {
            let c = clusters.get(i)?;
            (c.kind == Kind::Text).then(|| self.input.chars.get(c.chars.clone()).unwrap_or_default().iter().map(|c| c.c).collect())
        };
        let mut word = String::new();
        // Byte offset in `word` and end cluster of each cluster.
        let mut ends: Vec<(usize, usize)> = Vec::new();
        let mut i = word_start;
        while let Some(text) = letters(i) {
            word.push_str(&text);
            ends.push((word.len(), i + 1));
            if clusters.get(i).is_none_or(|c| c.break_after) || word.len() > 200 {
                break;
            }
            i += 1;
        }
        let trimmed = word.trim_start_matches(|c: char| !c.is_alphabetic());
        let skipped = word.len() - trimmed.len();
        let trimmed = trimmed.trim_end_matches(|c: char| !c.is_alphabetic());
        let language = &self.input.spans.get(clusters.get(word_start)?.span)?.format.language;
        let points = hyphenator(trimmed, language);
        points.iter().rev().filter_map(|p| ends.iter().find(|e| e.0 == p + skipped)).find_map(|&(_, end)| {
            if end > over || end <= start {
                return None;
            }
            let before: Length = clusters.get(end..over).unwrap_or_default().iter().map(|c| c.advance).sum();
            (x_over - before + (self.hyphen_width)(end - 1) <= room + TOLERANCE).then_some(Cut { end, hyphen: true, tabs })
        })
    }

    /// Width of the tab at cluster `at`, when the line is filled up to `x`.
    fn tab(&self, at: usize, x: Length, indent: Length, room: Length) -> Tab {
        let f = self.format;
        // Stops are measured from the start indent, not from the first-line indent.
        let here = x + indent;
        let explicit = f.tabs.iter().filter(|t| t.align != TabAlign::Bar).find(|t| t.position > here + TOLERANCE).copied();
        let plain = |position| TabStop { position, align: TabAlign::Start, leader: TabLeader::None };
        let stop = match explicit {
            // A hanging indent is a stop of its own.
            _ if here < -TOLERANCE && explicit.is_none_or(|t| t.position > Length::ZERO) => plain(Length::ZERO),
            Some(stop) => stop,
            None => {
                let step = self.default_tab.max(Length::pt(1.0)).0;
                plain(Length((here.0 + TOLERANCE.0).div_euclid(step).saturating_add(1).saturating_mul(step)))
            }
        };
        let (mut following, mut before_point) = (Length::ZERO, None);
        for i in at + 1..self.shaped.clusters.len() {
            if matches!(self.object(i), Some(Obj::Tab | Obj::LineBreak | Obj::PageBreak | Obj::ColumnBreak)) {
                break;
            }
            let Some(c) = self.shaped.clusters.get(i) else { break };
            let text = self.input.chars.get(c.chars.clone()).unwrap_or_default();
            if before_point.is_none() && text.iter().any(|c| c.c == '.' || c.c == ',') {
                before_point = Some(following);
            }
            following += c.advance;
        }
        let shift = match stop.align {
            TabAlign::End => following,
            TabAlign::Center => following / 2,
            TabAlign::Decimal => before_point.unwrap_or(following),
            _ => Length::ZERO,
        };
        let limit = (room - x).max(Length::ZERO);
        let mut width = (stop.position - here - shift).max(Length::ZERO);
        // A stop past the right edge ends at the edge instead of pushing the text to the next line.
        if stop.position > room + indent {
            width = width.min((limit - following).max(Length::ZERO));
        }
        Tab { cluster: at, width, leader: stop.leader }
    }
}

/// Narrowest and widest useful widths of the text: longest word, longest line without wrapping.
pub(super) fn content_widths(input: &Input, shaped: &Shaped) -> (Length, Length) {
    let (mut min, mut max, mut word, mut line) = (Length::ZERO, Length::ZERO, Length::ZERO, Length::ZERO);
    for c in &shaped.clusters {
        let object = match c.kind {
            Kind::Object(o) => input.objects.get(o),
            _ => None,
        };
        if matches!(object, Some(Obj::LineBreak)) {
            (word, line) = (Length::ZERO, Length::ZERO);
            continue;
        }
        line += c.advance;
        if c.kind == Kind::Space {
            word = Length::ZERO;
        } else {
            word += c.advance;
            (min, max) = (min.max(word), max.max(line));
        }
        if c.break_after {
            word = Length::ZERO;
        }
    }
    (min, max)
}

/// Splits a ligature into the characters it stands for, so that the caret can stop inside it.
pub(super) fn parts(text: &str) -> usize {
    graphemes(text).len().saturating_sub(1).max(1)
}
