//! Rewrites a flow of blocks into what OpenDocument can express, and finds how ranges cross paragraphs.

use super::Writer;
use crate::common::xml::Element;
use crate::text::edit::{append, slice};
use rt_document::{Block, Inline, Mark, MarkKind, OBJECT, Paragraph, Revision, RevisionKind, Run};
use std::collections::HashMap;
use std::sync::Arc;

/// The format name of the object that stands where deleted text was.
pub(super) const CHANGE: &str = "odf-change";

/// The deletion covering the end of `p`, if any.
fn deletion_at_end(p: &Paragraph) -> Option<(usize, Revision)> {
    p.marks.iter().find_map(|m| match &m.kind {
        MarkKind::Revision(r) if r.kind == RevisionKind::Deletion && m.range.end == p.text.len() => Some((m.range.start, r.clone())),
        _ => None,
    })
}

fn deletion_at_start(p: &Paragraph, revision: &Revision) -> Option<usize> {
    p.marks.iter().find_map(|m| match &m.kind {
        MarkKind::Revision(r) if r == revision && m.range.start == 0 => Some(m.range.end),
        _ => None,
    })
}

fn without_deletion(mut p: Paragraph, revision: &Revision) -> Paragraph {
    p.marks.retain(|m| !matches!(&m.kind, MarkKind::Revision(r) if r == revision));
    p
}

fn placeholder(p: &mut Paragraph, id: String) {
    let size = OBJECT.len_utf8();
    p.text.push(OBJECT);
    p.runs.push(Run { len: size, style: None, props: p.mark.clone() });
    p.inlines.push(Inline::Unknown { format: CHANGE.into(), xml: id, fallback: String::new() });
}

impl Writer<'_> {
    /// Moves deleted text out of the blocks and splits paragraphs at breaks that are not at their end.
    pub(super) fn prepare(&mut self, blocks: &[Arc<Block>]) -> Vec<Arc<Block>> {
        let mut out = Vec::with_capacity(blocks.len());
        let mut i = 0;
        while let Some(block) = blocks.get(i) {
            i += 1;
            let Block::Paragraph(p) = &**block else {
                out.push(block.clone());
                continue;
            };
            let plain = |m: &Mark| !matches!(&m.kind, MarkKind::Revision(r) if r.kind == RevisionKind::Deletion);
            let breaks = p.inlines.iter().any(|x| matches!(x, Inline::PageBreak | Inline::ColumnBreak));
            if p.marks.iter().all(plain) && !breaks {
                out.push(block.clone());
                continue;
            }
            let mut current = p.clone();
            // Deletions going on into the following paragraphs.
            while let Some((from, revision)) = deletion_at_end(&current) {
                let Some(mut next) = blocks.get(i).and_then(|b| b.as_paragraph()) else { break };
                if deletion_at_start(next, &revision).is_none() {
                    break;
                }
                let mut removed = vec![without_deletion(slice(&current, from..current.text.len()), &revision)];
                let end = loop {
                    i += 1;
                    let end = deletion_at_start(next, &revision).unwrap_or(0);
                    let following = blocks.get(i).and_then(|b| b.as_paragraph());
                    match following.filter(|f| end == next.text.len() && deletion_at_start(f, &revision).is_some()) {
                        Some(following) => {
                            removed.push(without_deletion(next.clone(), &revision));
                            next = following;
                        }
                        None => break end,
                    }
                };
                removed.push(without_deletion(slice(next, 0..end), &revision));
                let id = self.change_region("text:deletion", &revision, removed);
                let mut joined = slice(&current, 0..from);
                placeholder(&mut joined, id);
                append(&mut joined, slice(next, end..next.text.len()));
                current = joined;
            }
            current = self.remove_deletions(current);
            current.normalize();
            split_at_breaks(current, &mut out);
        }
        out
    }

    /// Deletions inside one paragraph.
    fn remove_deletions(&mut self, mut p: Paragraph) -> Paragraph {
        loop {
            let found = p.marks.iter().find_map(|m| match &m.kind {
                MarkKind::Revision(r) if r.kind == RevisionKind::Deletion => Some((m.range.clone(), r.clone())),
                _ => None,
            });
            let Some((range, revision)) = found else { return p };
            p.marks.retain(|m| !(m.range == range && matches!(&m.kind, MarkKind::Revision(r) if *r == revision)));
            let removed = slice(&p, range.clone());
            if removed.text.is_empty() {
                continue;
            }
            let id = self.change_region("text:deletion", &revision, vec![removed]);
            let mut joined = slice(&p, 0..range.start);
            placeholder(&mut joined, id);
            append(&mut joined, slice(&p, range.end..p.text.len()));
            p = joined;
        }
    }

    /// Records a tracked change and gives its identifier.
    pub(super) fn change_region(&mut self, kind: &str, revision: &Revision, removed: Vec<Paragraph>) -> String {
        let mut info = Element::new("office:change-info");
        for (name, value) in [("dc:creator", &revision.author), ("dc:date", &revision.date)] {
            let mut e = Element::new(name);
            e.text_node(value);
            info.push(e)
        }
        let mut change = Element::new(kind);
        if let RevisionKind::Format(old, _) = &revision.kind
            && !old.is_empty()
        {
            let mut style = Element::new("style:style").with("style:family", "text");
            style.push(crate::common::chars::write(old));
            change.set("rt:old-style", self.auto.intern("T", style));
        }
        change.push(info);
        if !removed.is_empty() {
            let blocks: Vec<Arc<Block>> = removed.into_iter().map(|p| Arc::new(Block::Paragraph(p))).collect();
            self.blocks(&blocks, &mut change);
        }
        let id = format!("ct{}", self.changes.len() + 1);
        let mut region = Element::new("text:changed-region").with("xml:id", id.clone()).with("text:id", id.clone());
        region.push(change);
        self.changes.push(region);
        id
    }
}

fn split_at_breaks(p: Paragraph, out: &mut Vec<Arc<Block>>) {
    let mut start = 0;
    let breaks: Vec<usize> = p
        .text
        .match_indices(OBJECT)
        .zip(&p.inlines)
        .filter(|(_, x)| matches!(x, Inline::PageBreak | Inline::ColumnBreak))
        .map(|((at, _), _)| at + OBJECT.len_utf8())
        .collect();
    // A column break that opens the paragraph and a break that closes it have their own attributes.
    let opening = matches!(p.inlines.first(), Some(Inline::ColumnBreak)) && p.text.starts_with(OBJECT);
    for end in breaks {
        if end < p.text.len() && !(opening && end == OBJECT.len_utf8()) {
            out.push(Arc::new(Block::Paragraph(slice(&p, start..end))));
            start = end;
        }
    }
    let rest = if start == 0 { p } else { slice(&p, start..p.text.len()) };
    out.push(Arc::new(Block::Paragraph(rest)));
}

/// How one mark relates to the same range in the neighbouring paragraphs.
#[derive(Clone)]
pub(super) struct Span {
    pub starts: bool,
    pub ends: bool,
    /// Identifier of a tracked insertion or format change.
    pub change: Option<String>,
}

/// Paragraph address and mark position.
type Key = (usize, usize);
pub(super) type Spans = HashMap<Key, Span>;

fn paragraphs<'a>(blocks: &'a [Arc<Block>], out: &mut Vec<&'a Paragraph>) {
    for block in blocks {
        match &**block {
            Block::Paragraph(p) => out.push(p),
            Block::Table(t) => t.rows.iter().flat_map(|r| &r.cells).for_each(|c| paragraphs(&c.blocks, out)),
        }
    }
}

impl Writer<'_> {
    pub(super) fn spans(&mut self, blocks: &[Arc<Block>]) -> Spans {
        let mut list = Vec::new();
        paragraphs(blocks, &mut list);
        let mut spans = Spans::new();
        // Comments and bookmarks are known by name: from the first paragraph to the last.
        let mut named: HashMap<String, (Key, Key)> = HashMap::new();
        for p in &list {
            for (n, mark) in p.marks.iter().enumerate() {
                let at = (std::ptr::from_ref(*p) as usize, n);
                let key = match &mark.kind {
                    MarkKind::Comment(id) => format!("c{}", id.0),
                    MarkKind::Bookmark { name } => format!("b{name}"),
                    _ => continue,
                };
                spans.insert(at, Span { starts: false, ends: false, change: None });
                named.entry(key).or_insert((at, at)).1 = at;
            }
        }
        for (first, last) in named.into_values() {
            if let Some(span) = spans.get_mut(&first) {
                span.starts = true
            }
            if let Some(span) = spans.get_mut(&last) {
                span.ends = true
            }
        }
        self.revision_spans(&list, &mut spans);
        spans
    }

    /// Changes have no name: a range goes on when it reaches the end and resumes at the start.
    fn revision_spans(&mut self, list: &[&Paragraph], spans: &mut Spans) {
        let mut open: Vec<(Revision, String, (usize, usize))> = Vec::new();
        for p in list {
            let mut still = Vec::new();
            for (n, mark) in p.marks.iter().enumerate() {
                let MarkKind::Revision(revision) = &mark.kind else { continue };
                if revision.kind == RevisionKind::Deletion {
                    continue;
                }
                let at = (std::ptr::from_ref(*p) as usize, n);
                let resumed = open.iter().position(|o| o.0 == *revision && mark.range.start == 0);
                let (id, starts) = match resumed {
                    Some(i) => (open.remove(i).1, false),
                    None => {
                        let kind = if revision.kind == RevisionKind::Insertion { "text:insertion" } else { "text:format-change" };
                        (self.change_region(kind, revision, Vec::new()), true)
                    }
                };
                let goes_on = mark.range.end == p.text.len();
                if goes_on {
                    still.push((revision.clone(), id.clone(), at));
                }
                spans.insert(at, Span { starts, ends: !goes_on, change: Some(id) });
            }
            for (_, _, last) in open.drain(..) {
                if let Some(span) = spans.get_mut(&last) {
                    span.ends = true
                }
            }
            open = still;
        }
        for (_, _, last) in open {
            if let Some(span) = spans.get_mut(&last) {
                span.ends = true
            }
        }
    }
}
