//! What every reader needs to assemble a document.

use rt_core::{Error, Length, NodeId, Result, Size};
use rt_document::{
    Anchor, Block, Borders, Cell, CellMerge, CharProps, Crop, Document, Drawing, DrawingKind, Inline, ListDef, ListId, ListLevel, Mark,
    MarkKind, Marker, Media, MediaId, Note, NoteId, NoteKind, NumberFormat, OBJECT, Paragraph, Row, Run, Shading, StyleId, Table,
    TableProps, TableWidth,
};
use std::sync::Arc;

/// Largest file any reader accepts.
pub const MAX_INPUT: usize = 128 << 20;
/// Most paragraphs and cells in one document.
pub(crate) const MAX_BLOCKS: usize = 500_000;
/// Deepest nesting of tables.
pub(crate) const MAX_TABLE_DEPTH: usize = 16;
/// Most grid columns in a table.
pub(crate) const MAX_COLUMNS: usize = 256;
/// Bytes of pictures in one document.
const MAX_MEDIA: usize = 256 << 20;

pub(crate) fn check_size(bytes: &[u8]) -> Result<()> {
    if bytes.len() > MAX_INPUT {
        return Err(Error::TooLarge(format!("more than {} MiB", MAX_INPUT >> 20)));
    }
    Ok(())
}

/// Text from outside, without the characters that have a meaning in [`Paragraph::text`] or none at all.
pub(crate) fn clean(text: &str) -> impl Iterator<Item = char> + '_ {
    text.chars().filter_map(|c| match c {
        '\n' | '\u{2029}' | '\u{b}' => Some('\u{2028}'),
        '\t' => Some(c),
        OBJECT | '\u{feff}' => None,
        c if c.is_control() => None,
        c => Some(c),
    })
}

/// Appends text with its format, merging it with the last run when equal.
pub(crate) fn push_text(p: &mut Paragraph, text: &str, style: Option<&StyleId>, props: &CharProps) {
    let start = p.text.len();
    p.text.extend(clean(text));
    push_run(p, p.text.len() - start, style, props);
}

pub(crate) fn push_inline(p: &mut Paragraph, inline: Inline, style: Option<&StyleId>, props: &CharProps) {
    p.text.push(OBJECT);
    p.inlines.push(inline);
    push_run(p, OBJECT.len_utf8(), style, props);
}

fn push_run(p: &mut Paragraph, len: usize, style: Option<&StyleId>, props: &CharProps) {
    if len == 0 {
        return;
    }
    match p.runs.last_mut() {
        Some(last) if last.style.as_ref() == style && last.props == *props => last.len += len,
        _ => p.runs.push(Run { len, style: style.cloned(), props: props.clone() }),
    }
}

/// Puts a link over `start..` of the paragraph, lengthening the previous one when it is the same.
pub(crate) fn add_link(p: &mut Paragraph, start: usize, url: &str, title: &str) {
    let end = p.text.len();
    if start >= end || url.is_empty() {
        return;
    }
    let kind = MarkKind::Link { url: url.to_owned(), title: title.to_owned() };
    match p.marks.last_mut() {
        Some(last) if last.kind == kind && last.range.end >= start => last.range.end = end,
        _ => p.marks.push(Mark { range: start..end, kind }),
    }
}

/// Removes the last character of the paragraph.
pub(crate) fn pop_char(p: &mut Paragraph) {
    if let Some(c) = p.text.pop() {
        if c == OBJECT {
            p.inlines.pop();
        }
        p.normalize();
    }
}

/// A container needs a block, and its last one must be a paragraph.
pub(crate) fn close_blocks(mut blocks: Vec<Arc<Block>>) -> Vec<Arc<Block>> {
    if !matches!(blocks.last().map(|b| &**b), Some(Block::Paragraph(_))) {
        blocks.push(paragraph_block(Paragraph::default()));
    }
    blocks
}

pub(crate) fn paragraph_block(p: Paragraph) -> Arc<Block> {
    Arc::new(Block::Paragraph(p))
}

/// Puts the blocks in the body of a new document.
pub(crate) fn set_body(doc: &mut Document, blocks: Vec<Arc<Block>>) {
    if let Some(section) = doc.sections.last_mut() {
        section.blocks = close_blocks(blocks);
    }
}

/// Stores a picture and returns it with its natural size, or `None` if it is not one we know.
pub(crate) fn add_image(doc: &mut Document, bytes: Vec<u8>) -> Option<(MediaId, Size)> {
    let mime = sniff_image(&bytes)?;
    let size = image_size(&bytes).unwrap_or_else(|| Size::new(Length::cm(5.0), Length::cm(5.0)));
    Some((add_media(doc, mime, bytes)?, size))
}

/// Stores media once, however often it is used.
pub(crate) fn add_media(doc: &mut Document, mime: &str, bytes: Vec<u8>) -> Option<MediaId> {
    if let Some((id, _)) = doc.media.iter().find(|(_, m)| m.bytes == bytes) {
        return Some(id.clone());
    }
    let total: usize = doc.media.values().map(|m| m.bytes.len()).sum();
    if total.saturating_add(bytes.len()) > MAX_MEDIA || doc.media.len() >= 10_000 {
        return None;
    }
    let extension = mime.rsplit(['/', '-']).next().unwrap_or("bin");
    let id = MediaId(format!("image{}.{extension}", doc.media.len() + 1));
    doc.media.insert(id.clone(), Arc::new(Media { mime: mime.to_owned(), bytes }));
    Some(id)
}

/// Type of a picture, from its first bytes.
pub(crate) fn sniff_image(bytes: &[u8]) -> Option<&'static str> {
    let magic: &[(&[u8], &str)] = &[
        (b"\x89PNG\r\n\x1a\n", "image/png"),
        (b"\xff\xd8\xff", "image/jpeg"),
        (b"GIF87a", "image/gif"),
        (b"GIF89a", "image/gif"),
        (b"BM", "image/bmp"),
        (b"II*\0", "image/tiff"),
        (b"MM\0*", "image/tiff"),
    ];
    if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        return Some("image/webp");
    }
    magic.iter().find(|(m, _)| bytes.starts_with(m)).map(|(_, mime)| *mime)
}

/// Size at 96 dots per inch.
pub(crate) fn image_size(bytes: &[u8]) -> Option<Size> {
    let s = imagesize::blob_size(bytes).ok()?;
    let side = |v: usize| Length::px(v.min(20_000) as f64);
    Some(Size::new(side(s.width), side(s.height)))
}

pub(crate) fn image_inline(media: MediaId, size: Size, description: &str) -> Inline {
    Inline::Drawing(Box::new(Drawing {
        id: NodeId::new(),
        kind: DrawingKind::Image { media, crop: Crop::default(), opacity: 1.0 },
        size,
        anchor: Anchor::Inline,
        rotation: 0.0,
        flip_horizontal: false,
        flip_vertical: false,
        border: None,
        name: String::new(),
        description: description.to_owned(),
    }))
}

pub(crate) fn add_list(doc: &mut Document, def: ListDef) -> ListId {
    let id = ListId(doc.lists.keys().next_back().map_or(1, |k| k.0.saturating_add(1)));
    Arc::make_mut(&mut doc.lists).insert(id, def);
    id
}

/// Changes the marker and start of one level of a list.
pub(crate) fn set_level(doc: &mut Document, list: ListId, level: u8, change: impl FnOnce(&mut ListLevel)) {
    if let Some(l) = Arc::make_mut(&mut doc.lists).get_mut(&list).and_then(|d| d.levels.get_mut(usize::from(level))) {
        change(l);
    }
}

/// Bullet or numbered level from the text of a marker such as `•`, `3.` or `b)`.
pub(crate) fn marker_from_text(text: &str, level: u8) -> (Marker, u32) {
    let body = text.trim().trim_start_matches('(').trim_end_matches(['.', ')']);
    let number = |format, start: u32| {
        let shown = text.trim().replacen(body, &format!("%{}", level + 1), 1);
        (Marker::Number { format, template: shown }, start)
    };
    let letter = |c: char, first: char| u32::from(c).saturating_sub(u32::from(first)) + 1;
    let mut chars = body.chars();
    match (body.parse::<u32>(), chars.next(), chars.next()) {
        (Ok(n), ..) => number(NumberFormat::Decimal, n),
        (_, Some(c @ ('i' | 'v' | 'x')), _) if body.chars().all(|c| "ivx".contains(c)) && text.trim() != body => {
            number(NumberFormat::LowerRoman, if c == 'i' { 1 } else { 5 })
        }
        (_, Some(_), _) if body.chars().all(|c| "IVX".contains(c)) && text.trim() != body => number(NumberFormat::UpperRoman, 1),
        (_, Some(c), None) if c.is_ascii_lowercase() && text.trim() != body => number(NumberFormat::LowerLetter, letter(c, 'a')),
        (_, Some(c), None) if c.is_ascii_uppercase() && text.trim() != body => number(NumberFormat::UpperLetter, letter(c, 'A')),
        _ => {
            let bullet = match text.trim() {
                "" | "·" | "\u{f0b7}" => "•",
                "o" => "◦",
                "\u{f0a7}" | "§" => "▪",
                other => other,
            };
            (Marker::Bullet(bullet.chars().take(4).collect()), 1)
        }
    }
}

pub(crate) fn add_note(doc: &mut Document, kind: NoteKind, blocks: Vec<Arc<Block>>) -> NoteId {
    let id = NoteId(doc.notes.keys().next_back().map_or(1, |k| k.0.saturating_add(1)));
    doc.notes.insert(id, Arc::new(Note { kind, custom: None, blocks: close_blocks(blocks) }));
    id
}

/// Rows left to cover below a merged cell, and what their cells take from it.
#[derive(Clone, Default)]
struct Merge {
    rows: u32,
    cell: Option<(u16, Borders, Option<Shading>)>,
}

/// Cells collected row by row; rows and column spans become a grid.
#[derive(Default)]
pub(crate) struct TableBuilder {
    rows: Vec<Row>,
    /// For each column, the vertical merge that still covers it.
    open: Vec<Merge>,
    column: usize,
}

impl TableBuilder {
    pub fn start_row(&mut self, header: bool) {
        self.rows.push(Row { header, ..Row::default() });
        self.column = 0;
    }

    pub fn current_row(&mut self) -> Option<&mut Row> {
        self.rows.last_mut()
    }

    /// Adds a cell that covers `columns` columns and `rows` rows.
    pub fn push(&mut self, mut cell: Cell, columns: usize, rows: usize) {
        if self.rows.is_empty() {
            self.start_row(false);
        }
        self.fill_merged();
        if self.column >= MAX_COLUMNS {
            return;
        }
        let span = columns.clamp(1, MAX_COLUMNS - self.column) as u16;
        cell.span = span;
        cell.blocks = close_blocks(std::mem::take(&mut cell.blocks));
        if rows > 1 {
            cell.merge = CellMerge::Start;
            self.open.resize(self.open.len().max(self.column + 1), Merge::default());
            if let Some(open) = self.open.get_mut(self.column) {
                let rows = u32::try_from(rows - 1).unwrap_or(u32::MAX).min(10_000);
                *open = Merge { rows, cell: Some((span, cell.borders, cell.shading)) };
            }
        }
        self.column += usize::from(span);
        if let Some(row) = self.rows.last_mut() {
            row.cells.push(cell);
        }
    }

    /// Adds the continuation cells that a merge from above puts at the current column.
    fn fill_merged(&mut self) {
        while let Some(open) = self.open.get_mut(self.column).filter(|o| o.rows > 0) {
            open.rows -= 1;
            let Some((span, borders, shading)) = open.cell else { break };
            self.column += usize::from(span);
            if let Some(row) = self.rows.last_mut() {
                row.cells.push(Cell { span, borders, shading, merge: CellMerge::Continue, ..Cell::default() });
            }
        }
    }

    pub fn end_row(&mut self) {
        self.fill_merged();
    }

    /// `None` when there is no cell at all. `widths` is used when it matches the number of columns.
    pub fn finish(mut self, widths: &[Length], text_width: Length, props: TableProps) -> Option<Table> {
        self.rows.retain(|r| !r.cells.is_empty());
        let columns = self.rows.iter().map(|r| r.cells.iter().map(|c| usize::from(c.span)).sum()).max()?;
        for row in &mut self.rows {
            let used: usize = row.cells.iter().map(|c| usize::from(c.span)).sum();
            row.cells.extend((used..columns).map(|_| Cell::default()));
        }
        let grid = if widths.len() == columns && widths.iter().all(|w| w.0 > 0) {
            widths.to_vec()
        } else {
            vec![text_width / columns.max(1) as i64; columns]
        };
        let width = TableWidth::Fixed(grid.iter().copied().sum());
        Some(Table { id: NodeId::new(), style: None, props: TableProps { width, ..props }, grid, rows: self.rows, position: None })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hostile_characters_are_removed() {
        let mut p = Paragraph::default();
        push_text(&mut p, "a\u{fffc}\0b\nc", None, &CharProps::default());
        assert_eq!(p.text, "ab\u{2028}c");
        assert_eq!(p.runs.iter().map(|r| r.len).sum::<usize>(), p.text.len());
    }

    #[test]
    fn merged_cells_get_continuations() {
        let mut t = TableBuilder::default();
        t.start_row(false);
        t.push(Cell::default(), 1, 2);
        t.push(Cell::default(), 1, 1);
        t.start_row(false);
        t.push(Cell::default(), 1, 1);
        t.end_row();
        let table = t.finish(&[], Length::cm(10.0), TableProps::default()).map(|t| t.rows);
        let merges = table.map(|r| r.iter().map(|r| r.cells.iter().map(|c| c.merge).collect::<Vec<_>>()).collect::<Vec<_>>());
        assert_eq!(merges, Some(vec![vec![CellMerge::Start, CellMerge::None], vec![CellMerge::Continue, CellMerge::None]]));
    }

    #[test]
    fn markers_are_recognised() {
        assert!(matches!(marker_from_text("3.", 0).0, Marker::Number { format: NumberFormat::Decimal, .. }));
        assert_eq!(marker_from_text("b)", 1), (Marker::Number { format: NumberFormat::LowerLetter, template: "%2)".into() }, 2));
        assert_eq!(marker_from_text("o", 0).0, Marker::Bullet("◦".into()));
    }
}
