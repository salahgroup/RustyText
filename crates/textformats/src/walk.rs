//! What every writer needs to go through a document.

use rt_document::{Block, Document, Inline, ListId, Mark, MarkKind, Marker, OBJECT, Paragraph, Revision, RevisionKind, Run, Table};
use std::collections::BTreeMap;
use std::sync::Arc;

/// A stretch of a paragraph with one format, one link and one revision.
pub(crate) struct Segment<'a> {
    pub piece: Piece<'a>,
    pub run: &'a Run,
    /// URL and title.
    pub link: Option<(&'a str, &'a str)>,
    pub revision: Option<&'a Revision>,
    pub start: usize,
}

impl Segment<'_> {
    /// Text removed under change tracking; formats without revisions leave it out.
    pub fn deleted(&self) -> bool {
        self.revision.is_some_and(|r| r.kind == RevisionKind::Deletion)
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Piece<'a> {
    Text(&'a str),
    Object(&'a Inline),
}

static PLAIN: std::sync::LazyLock<Run> = std::sync::LazyLock::new(|| Run { len: 0, style: None, props: Default::default() });

/// Cuts the paragraph where anything changes. Broken run lengths or marks never cause a failure.
pub(crate) fn segments(p: &Paragraph) -> Vec<Segment<'_>> {
    let text = p.text.as_str();
    let mut cuts: Vec<usize> = vec![0, text.len()];
    cuts.extend(p.runs_with_ranges().map(|(r, _)| r.end));
    cuts.extend(p.marks.iter().flat_map(|m| [m.range.start, m.range.end]));
    cuts.extend(text.match_indices(OBJECT).flat_map(|(i, s)| [i, i + s.len()]));
    cuts.retain(|&c| c <= text.len() && text.is_char_boundary(c));
    cuts.sort_unstable();
    cuts.dedup();
    let mut runs = p.runs_with_ranges().peekable();
    let mut inlines = p.inlines.iter();
    // Links and revisions are swept in order of their start, so that many of them stay quick.
    let mut waiting: Vec<_> = p.marks.iter().filter(|m| matches!(m.kind, MarkKind::Link { .. } | MarkKind::Revision(_))).collect();
    waiting.sort_by_key(|m| m.range.start);
    let mut waiting = waiting.into_iter().peekable();
    let mut active: Vec<&Mark> = Vec::new();
    let mut out = Vec::new();
    for pair in cuts.windows(2) {
        let &[start, end] = pair else { continue };
        let Some(part) = text.get(start..end) else { continue };
        while runs.peek().is_some_and(|(r, _)| r.end <= start) {
            runs.next();
        }
        let run = runs.peek().map_or(&*PLAIN, |(_, run)| *run);
        while let Some(mark) = waiting.next_if(|m| m.range.start <= start) {
            active.push(mark);
        }
        active.retain(|m| m.range.end > start);
        let covering = || active.iter().filter(|m| end <= m.range.end);
        let link = covering().find_map(|m| match &m.kind {
            MarkKind::Link { url, title } => Some((url.as_str(), title.as_str())),
            _ => None,
        });
        let revision = covering().find_map(|m| match &m.kind {
            MarkKind::Revision(r) => Some(r),
            _ => None,
        });
        let piece = if part.starts_with(OBJECT) {
            match inlines.next() {
                Some(inline) => Piece::Object(inline),
                None => continue,
            }
        } else {
            Piece::Text(part)
        };
        out.push(Segment { piece, run, link, revision, start });
    }
    out
}

/// Every block of the body, section after section.
pub(crate) fn body(doc: &Document) -> impl Iterator<Item = &Arc<Block>> {
    doc.sections.iter().flat_map(|s| &s.blocks)
}

/// Number of rows covered by the merged cell at `column` of `row`.
pub(crate) fn row_span(table: &Table, row: usize, column: usize) -> usize {
    let continues = |r: &rt_document::Row| {
        let mut at = 0;
        r.cells.iter().any(|c| {
            let found = at == column && c.merge == rt_document::CellMerge::Continue;
            at += usize::from(c.span);
            found
        })
    };
    1 + table.rows.iter().skip(row + 1).take_while(|r| continues(r)).count()
}

/// Gives each numbered paragraph the label it shows.
#[derive(Default)]
pub(crate) struct Numbering(BTreeMap<ListId, [Option<u32>; 9]>);

impl Numbering {
    /// Label, level and number of the paragraph, if it is in a list.
    pub fn label(&mut self, doc: &Document, p: &Paragraph) -> Option<(String, u8, u32)> {
        let list = doc.list_of(p)?;
        let def = doc.lists.get(&list.list)?;
        let level = usize::from(list.level.min(8));
        let spec = def.levels.get(level)?;
        let counts = self.0.entry(list.list).or_default();
        let next = list.restart.unwrap_or_else(|| counts.get(level).copied().flatten().map_or(spec.start, |n| n.saturating_add(1)));
        for (i, count) in counts.iter_mut().enumerate() {
            match i.cmp(&level) {
                std::cmp::Ordering::Equal => *count = Some(next),
                std::cmp::Ordering::Greater => *count = None,
                std::cmp::Ordering::Less => {}
            }
        }
        let label = match &spec.marker {
            Marker::None => String::new(),
            Marker::Bullet(b) => b.clone(),
            Marker::Number { format, template } => {
                let mut label = template.clone();
                for (i, l) in def.levels.iter().take(level + 1).enumerate() {
                    let n = counts.get(i).copied().flatten().unwrap_or(l.start);
                    let format = match &l.marker {
                        Marker::Number { format: own, .. } => *own,
                        _ => *format,
                    };
                    label = label.replace(&format!("%{}", i + 1), &format.write(n));
                }
                label
            }
        };
        Some((label, level as u8, next))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rt_document::{ListDef, ListRef};

    #[test]
    fn segments_follow_marks_and_survive_bad_ones() {
        let mut p = Paragraph::new("abécd");
        p.marks.push(Mark { range: 1..4, kind: MarkKind::Link { url: "u".into(), title: String::new() } });
        p.marks.push(Mark { range: 3..99, kind: MarkKind::Bookmark { name: "b".into() } });
        p.runs[0].len = 2;
        let parts: Vec<_> = segments(&p).iter().map(|s| (matches!(s.piece, Piece::Text(_)), s.start, s.link.is_some())).collect();
        assert_eq!(parts, [(true, 0, false), (true, 1, true), (true, 2, true), (true, 4, false)]);
    }

    #[test]
    fn nested_numbers_are_counted() {
        let mut doc = Document::new();
        let id = crate::build::add_list(&mut doc, ListDef::numbers());
        let mut n = Numbering::default();
        let mut label = |level| {
            let p = Paragraph { list: Some(ListRef { list: id, level, restart: None }), ..Paragraph::default() };
            n.label(&doc, &p).map(|l| l.0)
        };
        let got: Vec<_> = [0, 1, 1, 0, 1].into_iter().filter_map(&mut label).collect();
        assert_eq!(got, ["1.", "a.", "b.", "2.", "a."]);
    }
}
