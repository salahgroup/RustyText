//! The invariants of the document model, all in one place.

use crate::access::{self, MAX_DEPTH};
use rt_core::NodeId;
use rt_document::{Block, CellMerge, Document, Drawing, DrawingKind, Inline, MarkKind, NoteId, OBJECT, Paragraph, Table};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

#[derive(Default)]
struct Seen {
    ids: HashSet<NodeId>,
    notes: BTreeMap<NoteId, usize>,
}

/// Checks every invariant of the model; the error names the first one broken.
pub fn check(doc: &Document) -> Result<(), String> {
    let mut seen = Seen::default();
    if doc.sections.is_empty() {
        return Err("no section".into());
    }
    for s in &doc.sections {
        unique(&mut seen, s.id)?;
        blocks(doc, &s.blocks, &mut seen, 0)?;
        for h in [&s.page.header, &s.page.footer] {
            for list in [&h.default, &h.first, &h.even].into_iter().flatten().filter(|l| !l.is_empty()) {
                blocks(doc, list, &mut seen, 0)?;
            }
        }
    }
    for n in doc.notes.values() {
        blocks(doc, &n.blocks, &mut seen, 0)?;
    }
    for c in doc.comments.values() {
        blocks(doc, &c.blocks, &mut seen, 0)?;
        if c.parent.is_some_and(|p| !doc.comments.contains_key(&p)) {
            return Err("comment replies to a missing one".into());
        }
    }
    for id in doc.notes.keys() {
        if seen.notes.get(id) != Some(&1) {
            return Err(format!("note {} is referenced {:?} times", id.0, seen.notes.get(id)));
        }
    }
    if seen.notes.len() != doc.notes.len() {
        return Err("reference to a missing note".into());
    }
    Ok(())
}

fn unique(seen: &mut Seen, id: NodeId) -> Result<(), String> {
    if seen.ids.insert(id) { Ok(()) } else { Err(format!("id {id} used twice")) }
}

fn blocks(doc: &Document, list: &[Arc<Block>], seen: &mut Seen, depth: usize) -> Result<(), String> {
    if !matches!(list.last().map(|b| &**b), Some(Block::Paragraph(_))) {
        return Err("a container does not end on a paragraph".into());
    }
    if depth > MAX_DEPTH {
        return Err("nesting too deep".into());
    }
    for block in list {
        unique(seen, block.id())?;
        match &**block {
            Block::Paragraph(p) => paragraph(doc, p, seen, depth)?,
            Block::Table(t) => table(doc, t, seen, depth)?,
        }
    }
    Ok(())
}

fn table(doc: &Document, t: &Table, seen: &mut Seen, depth: usize) -> Result<(), String> {
    if t.grid.is_empty() || t.rows.is_empty() {
        return Err("empty table".into());
    }
    // Span of the merge open at each grid column.
    let mut above: BTreeMap<usize, (u16, CellMerge)> = BTreeMap::new();
    for row in &t.rows {
        let mut column = 0;
        let mut here = BTreeMap::new();
        for cell in &row.cells {
            unique(seen, cell.id)?;
            if cell.span == 0 {
                return Err("cell spanning nothing".into());
            }
            if cell.merge == CellMerge::Continue && !matches!(above.get(&column), Some((s, m)) if *s == cell.span && *m != CellMerge::None)
            {
                return Err("vertical merge without a start".into());
            }
            here.insert(column, (cell.span, cell.merge));
            column += usize::from(cell.span);
            blocks(doc, &cell.blocks, seen, depth + 1)?;
        }
        if column != t.grid.len() {
            return Err(format!("row covers {column} columns out of {}", t.grid.len()));
        }
        if above.iter().any(|(c, (_, m))| *m == CellMerge::Start && here.get(c).is_none_or(|h| h.1 != CellMerge::Continue)) {
            return Err("vertical merge of one cell".into());
        }
        above = here;
    }
    if above.values().any(|(_, m)| *m == CellMerge::Start) {
        return Err("vertical merge starting on the last row".into());
    }
    Ok(())
}

fn paragraph(doc: &Document, p: &Paragraph, seen: &mut Seen, depth: usize) -> Result<(), String> {
    let mut at = 0;
    for (i, run) in p.runs.iter().enumerate() {
        at += run.len;
        if run.len == 0 || !p.text.is_char_boundary(at) {
            return Err(format!("bad run in {:?}", p.text));
        }
        if i > 0 && p.runs[i - 1].style == run.style && p.runs[i - 1].props == run.props {
            return Err("two equal neighbouring runs".into());
        }
    }
    if at != p.text.len() {
        return Err(format!("runs cover {at} bytes of {}", p.text.len()));
    }
    if p.text.matches(OBJECT).count() != p.inlines.len() {
        return Err("objects and placeholders differ".into());
    }
    if p.list.is_some_and(|l| l.level > 8 || (l.list.0 != 0 && !doc.lists.contains_key(&l.list))) {
        return Err("bad list reference".into());
    }
    for m in &p.marks {
        let r = &m.range;
        if r.start > r.end || !p.text.is_char_boundary(r.start) || !p.text.is_char_boundary(r.end) {
            return Err(format!("bad mark range {r:?}"));
        }
        if let MarkKind::Comment(id) = m.kind
            && !doc.comments.contains_key(&id)
        {
            return Err("mark of a missing comment".into());
        }
    }
    for inline in &p.inlines {
        match inline {
            Inline::Note(id) => *seen.notes.entry(*id).or_default() += 1,
            Inline::Drawing(d) => drawing(doc, d, seen, depth)?,
            _ => {}
        }
    }
    Ok(())
}

fn drawing(doc: &Document, d: &Drawing, seen: &mut Seen, depth: usize) -> Result<(), String> {
    unique(seen, d.id)?;
    match &d.kind {
        DrawingKind::Image { media, .. } if !doc.media.contains_key(media) => Err("missing picture".into()),
        DrawingKind::Group(children) if depth < MAX_DEPTH => children.iter().try_for_each(|(_, c)| drawing(doc, c, seen, depth + 1)),
        _ => {
            let mut lists = Vec::new();
            access::drawing_lists(d, 0, &mut lists);
            lists.iter().filter(|(_, l)| !l.is_empty()).try_for_each(|(_, l)| blocks(doc, l, seen, depth + 1))
        }
    }
}
