//! Reaching blocks and paragraphs in any story, frames included, and walking them in reading order.

use rt_core::NodeId;
use rt_document::{Block, CellMerge, Document, Drawing, DrawingKind, HeaderVariant, Inline, Paragraph, Path, Position, Step, Story, Table};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

/// Deepest nesting of tables, groups and frames that is followed.
pub(crate) const MAX_DEPTH: usize = 32;

pub(crate) type Blocks = Vec<Arc<Block>>;

/// Blocks of a story other than the body.
pub(crate) fn story_list(doc: &Document, story: Story) -> Option<&Blocks> {
    match story {
        Story::Body => None,
        Story::Header { section, variant } => doc.sections.get(section)?.page.header.get(variant),
        Story::Footer { section, variant } => doc.sections.get(section)?.page.footer.get(variant),
        Story::Note(id) => doc.notes.get(&id).map(|n| &n.blocks),
        Story::Comment(id) => doc.comments.get(&id).map(|c| &c.blocks),
        Story::Frame(id) => {
            let (host, index) = find_drawing(doc, id)?;
            match paragraph(doc, &host)?.inlines.get(index)? {
                Inline::Drawing(d) => frame_blocks(d, id, 0),
                _ => None,
            }
        }
    }
}

fn frame_blocks(d: &Drawing, id: NodeId, depth: usize) -> Option<&Blocks> {
    match &d.kind {
        DrawingKind::TextFrame { blocks, .. } if d.id == id => Some(blocks),
        DrawingKind::Shape(shape) if d.id == id => Some(&shape.blocks),
        DrawingKind::Group(children) if depth < MAX_DEPTH => children.iter().find_map(|(_, c)| frame_blocks(c, id, depth + 1)),
        _ => None,
    }
}

pub(crate) fn frame_blocks_mut(d: &mut Drawing, id: NodeId, depth: usize) -> Option<&mut Blocks> {
    let own = d.id == id;
    match &mut d.kind {
        DrawingKind::TextFrame { blocks, .. } if own => Some(blocks),
        DrawingKind::Shape(shape) if own => Some(&mut shape.blocks),
        DrawingKind::Group(children) if depth < MAX_DEPTH => children.iter_mut().find_map(|(_, c)| frame_blocks_mut(c, id, depth + 1)),
        _ => None,
    }
}

/// Every block list held by a drawing, groups included.
pub(crate) fn drawing_lists<'a>(d: &'a Drawing, depth: usize, out: &mut Vec<(NodeId, &'a Blocks)>) {
    match &d.kind {
        DrawingKind::TextFrame { blocks, .. } => out.push((d.id, blocks)),
        DrawingKind::Shape(shape) => out.push((d.id, &shape.blocks)),
        DrawingKind::Group(children) if depth < MAX_DEPTH => children.iter().for_each(|(_, c)| drawing_lists(c, depth + 1, out)),
        _ => {}
    }
}

/// Calls `visit` on every paragraph of a list with its path, cells included.
pub(crate) fn walk<'a>(blocks: &'a [Arc<Block>], path: &mut Path, base: usize, visit: &mut dyn FnMut(&Path, &'a Paragraph)) {
    for (i, block) in blocks.iter().enumerate() {
        path.push(Step::Block(base + i));
        match &**block {
            Block::Paragraph(p) => visit(path, p),
            Block::Table(t) if path.len() < 2 * MAX_DEPTH => {
                for (row, r) in t.rows.iter().enumerate() {
                    for (cell, c) in r.cells.iter().enumerate() {
                        path.push(Step::Cell { row, cell });
                        walk(&c.blocks, path, 0, visit);
                        path.pop();
                    }
                }
            }
            Block::Table(_) => {}
        }
        path.pop();
    }
}

/// Stories of the document except text frames, which live inside these.
pub(crate) fn main_stories(doc: &Document) -> Vec<Story> {
    let mut out = vec![Story::Body];
    for (section, s) in doc.sections.iter().enumerate() {
        for variant in [HeaderVariant::Default, HeaderVariant::First, HeaderVariant::Even] {
            if s.page.header.get(variant).is_some() {
                out.push(Story::Header { section, variant });
            }
            if s.page.footer.get(variant).is_some() {
                out.push(Story::Footer { section, variant });
            }
        }
    }
    out.extend(doc.notes.keys().map(|id| Story::Note(*id)));
    out.extend(doc.comments.keys().map(|id| Story::Comment(*id)));
    out
}

/// Calls `visit` on every paragraph of a story, frames not followed.
pub(crate) fn walk_story<'a>(doc: &'a Document, story: Story, visit: &mut dyn FnMut(&Path, &'a Paragraph)) {
    let mut path = Vec::new();
    if story == Story::Body {
        let mut base = 0;
        for section in &doc.sections {
            walk(&section.blocks, &mut path, base, visit);
            base += section.blocks.len();
        }
    } else if let Some(list) = story_list(doc, story) {
        walk(list, &mut path, 0, visit);
    }
}

/// Every paragraph of the document with its position at offset 0, frames included.
pub(crate) fn all_paragraphs(doc: &Document) -> Vec<(Position, &Paragraph)> {
    let mut out: Vec<(Position, &Paragraph)> = Vec::new();
    for story in main_stories(doc) {
        walk_story(doc, story, &mut |path, p| out.push((Position { story, path: path.clone(), offset: 0 }, p)));
    }
    let mut i = 0;
    while let Some(&(_, p)) = out.get(i) {
        i += 1;
        let mut lists = Vec::new();
        for inline in &p.inlines {
            if let Inline::Drawing(d) = inline {
                drawing_lists(d, 0, &mut lists);
            }
        }
        for (id, list) in lists {
            let story = Story::Frame(id);
            walk(list, &mut Vec::new(), 0, &mut |path, p| out.push((Position { story, path: path.clone(), offset: 0 }, p)));
        }
        if out.len() > 10_000_000 {
            break;
        }
    }
    out
}

fn holds(d: &Drawing, id: NodeId, depth: usize) -> bool {
    d.id == id || matches!(&d.kind, DrawingKind::Group(c) if depth < MAX_DEPTH && c.iter().any(|(_, c)| holds(c, id, depth + 1)))
}

thread_local! {
    /// Where drawings were last found: typing in a frame must not search the document at every key.
    static HOSTS: RefCell<HashMap<NodeId, (Position, usize)>> = RefCell::default();
}

/// Paragraph and inline index holding the drawing `id` (or the group around it).
pub(crate) fn find_drawing(doc: &Document, id: NodeId) -> Option<(Position, usize)> {
    let cached = HOSTS.with_borrow(|h| h.get(&id).cloned());
    // A remembered place is only a hint: it is checked against this document.
    let still_there = cached.filter(|(at, index)| {
        // A frame host is looked up again, so that a stale hint cannot lead round in circles.
        !matches!(at.story, Story::Frame(_))
            && paragraph(doc, at).and_then(|p| p.inlines.get(*index)).is_some_and(|i| matches!(i, Inline::Drawing(d) if holds(d, id, 0)))
    });
    if still_there.is_some() {
        return still_there;
    }
    let found = search_drawing(doc, id)?;
    HOSTS.with_borrow_mut(|h| {
        if h.len() >= 1_000 {
            h.clear();
        }
        h.insert(id, found.clone());
    });
    Some(found)
}

/// Searches the whole document for the drawing.
fn search_drawing(doc: &Document, id: NodeId) -> Option<(Position, usize)> {
    let index_in = |p: &Paragraph| p.inlines.iter().position(|i| matches!(i, Inline::Drawing(d) if holds(d, id, 0)));
    let mut found = None;
    let mut hosts: Vec<(Story, &Blocks)> = Vec::new();
    for story in main_stories(doc) {
        walk_story(doc, story, &mut |path, p| {
            if found.is_none() {
                if let Some(i) = index_in(p) {
                    found = Some((Position { story, path: path.clone(), offset: 0 }, i));
                }
                for inline in &p.inlines {
                    if let Inline::Drawing(d) = inline {
                        let mut lists = Vec::new();
                        drawing_lists(d, 0, &mut lists);
                        hosts.extend(lists.into_iter().map(|(id, l)| (Story::Frame(id), l)));
                    }
                }
            }
        });
        if found.is_some() {
            return found;
        }
    }
    let mut n = 0;
    while let Some(&(story, list)) = hosts.get(n) {
        n += 1;
        walk(list, &mut Vec::new(), 0, &mut |path, p| {
            if found.is_none() {
                found = index_in(p).map(|i| (Position { story, path: path.clone(), offset: 0 }, i));
                for inline in &p.inlines {
                    if let Inline::Drawing(d) = inline {
                        let mut lists = Vec::new();
                        drawing_lists(d, 0, &mut lists);
                        hosts.extend(lists.into_iter().map(|(id, l)| (Story::Frame(id), l)));
                    }
                }
            }
        });
        if found.is_some() || hosts.len() > 100_000 {
            break;
        }
    }
    found
}

/// Number of blocks in the list at `prefix`: empty for the top of the story, else ending on a cell.
pub(crate) fn len(doc: &Document, story: Story, prefix: &[Step]) -> usize {
    match prefix.split_last() {
        None if story == Story::Body => doc.sections.iter().map(|s| s.blocks.len()).sum(),
        None => story_list(doc, story).map_or(0, Vec::len),
        Some(_) => cell_list(doc, story, prefix).map_or(0, Vec::len),
    }
}

fn cell_list<'a>(doc: &'a Document, story: Story, prefix: &[Step]) -> Option<&'a Blocks> {
    let (Step::Cell { row, cell }, table) = prefix.split_last()? else { return None };
    let Block::Table(t) = &**block(doc, story, table)? else { return None };
    Some(&t.rows.get(*row)?.cells.get(*cell)?.blocks)
}

/// Block at a path ending on [`Step::Block`].
pub(crate) fn block<'a>(doc: &'a Document, story: Story, path: &[Step]) -> Option<&'a Arc<Block>> {
    if path.len() > 2 * MAX_DEPTH {
        return None;
    }
    let (Step::Block(first), mut rest) = path.split_first()? else { return None };
    let mut at = if story == Story::Body {
        let (s, i) = doc.locate(*first)?;
        doc.sections.get(s)?.blocks.get(i)?
    } else {
        story_list(doc, story)?.get(*first)?
    };
    while let [Step::Cell { row, cell }, Step::Block(i), tail @ ..] = rest {
        let Block::Table(t) = &**at else { return None };
        at = t.rows.get(*row)?.cells.get(*cell)?.blocks.get(*i)?;
        rest = tail;
    }
    rest.is_empty().then_some(at)
}

/// Paragraph at a position, frames included.
pub(crate) fn paragraph<'a>(doc: &'a Document, at: &Position) -> Option<&'a Paragraph> {
    block(doc, at.story, &at.path)?.as_paragraph()
}

pub(crate) fn table<'a>(doc: &'a Document, story: Story, path: &[Step]) -> Option<&'a Table> {
    block(doc, story, path)?.as_table()
}

/// A cell hidden under the one that starts a vertical merge.
fn hidden(t: &Table, row: usize, cell: usize) -> bool {
    t.rows.get(row).and_then(|r| r.cells.get(cell)).is_some_and(|c| c.merge == CellMerge::Continue)
}

/// First (or last, when `back`) paragraph inside the block at `path`.
pub(crate) fn edge_paragraph(doc: &Document, story: Story, mut path: Path, back: bool) -> Option<Path> {
    loop {
        match &**block(doc, story, &path)? {
            Block::Paragraph(_) => return Some(path),
            Block::Table(t) => {
                let mut cells = t.rows.iter().enumerate().flat_map(|(r, row)| (0..row.cells.len()).map(move |c| (r, c)));
                let (row, cell) = if back { cells.rfind(|&(r, c)| !hidden(t, r, c))? } else { cells.find(|&(r, c)| !hidden(t, r, c))? };
                let n = t.rows.get(row)?.cells.get(cell)?.blocks.len();
                path.push(Step::Cell { row, cell });
                path.push(Step::Block(if back { n.checked_sub(1)? } else { 0 }));
            }
        }
    }
}

/// Paragraph after (or before, when `back`) the one at `path`, in reading order.
pub(crate) fn step_paragraph(doc: &Document, story: Story, path: &[Step], back: bool) -> Option<Path> {
    let mut path = path.to_vec();
    loop {
        let Some(Step::Block(i)) = path.pop() else { return None };
        let next = if back { i.checked_sub(1) } else { Some(i + 1) };
        if let Some(n) = next.filter(|n| *n < len(doc, story, &path)) {
            path.push(Step::Block(n));
            return edge_paragraph(doc, story, path, back);
        }
        let Some(Step::Cell { row, cell }) = path.pop() else { return None };
        let t = table(doc, story, &path)?;
        let cells: Vec<(usize, usize)> = t
            .rows
            .iter()
            .enumerate()
            .flat_map(|(r, row)| (0..row.cells.len()).map(move |c| (r, c)))
            .filter(|&(r, c)| !hidden(t, r, c) || (r, c) == (row, cell))
            .collect();
        let here = cells.iter().position(|&at| at == (row, cell))?;
        let other = if back { here.checked_sub(1) } else { Some(here + 1) };
        if let Some(&(row, cell)) = other.and_then(|i| cells.get(i)) {
            let n = t.rows.get(row)?.cells.get(cell)?.blocks.len();
            path.push(Step::Cell { row, cell });
            path.push(Step::Block(if back { n.checked_sub(1)? } else { 0 }));
            return edge_paragraph(doc, story, path, back);
        }
        // Out of the table: go on from the table block itself.
    }
}

/// First or last position of a story.
pub(crate) fn story_edge(doc: &Document, story: Story, back: bool) -> Option<Position> {
    let n = len(doc, story, &[]);
    let path = edge_paragraph(doc, story, vec![Step::Block(if back { n.checked_sub(1)? } else { 0 })], back)?;
    let offset = if back { block(doc, story, &path)?.as_paragraph()?.text.len() } else { 0 };
    Some(Position { story, path, offset })
}

/// Whether a story is the body or a frame anchored in it.
pub(crate) fn in_body(doc: &Document, mut story: Story) -> bool {
    for _ in 0..MAX_DEPTH {
        match story {
            Story::Body => return true,
            Story::Frame(id) => match find_drawing(doc, id) {
                Some((host, _)) => story = host.story,
                None => break,
            },
            _ => break,
        }
    }
    false
}
