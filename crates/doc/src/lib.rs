//! Word 97-2003 files (DOC), read only.

mod binary;
mod fields;
mod format;
mod media;
mod meta;
mod stories;
mod styles;
mod table;

use binary::*;
use format::*;
use rt_core::Result;
use rt_document::*;
use std::collections::BTreeMap;
use std::sync::Arc;
use table::Blocks;

/// Reads an unencrypted Word 97–2003 compound document.
pub fn read(bytes: &[u8]) -> Result<Document> {
    let f = File::open(bytes)?;
    let fonts = styles::fonts(&f)?;
    let mut doc = Document {
        styles: Arc::new(styles::styles(&f, &fonts)?),
        lists: Arc::new(styles::lists(&f, &fonts)?),
        meta: meta::summary(&f.summary),
        ..Document::new()
    };
    let mut r = Reader {
        styles: doc.styles.clone(),
        file: &f,
        text: f.text()?,
        fonts,
        pap: Runs::load(&f, true)?,
        chp: Runs::load(&f, false)?,
        authors: stories::strings(f.part(51)?)?,
        notes: BTreeMap::new(),
        marks: BTreeMap::new(),
        pictures: media::Pictures::default(),
        budget: 32 << 20,
    };
    r.pictures.load_shapes(&f)?;
    r.stories(&mut doc)?;
    doc.media = r.pictures.media;
    Ok(doc)
}

struct Reader<'a> {
    styles: Arc<StyleSheet>,
    file: &'a File,
    text: Text<'a>,
    fonts: Vec<String>,
    pap: Runs<'a>,
    chp: Runs<'a>,
    authors: Vec<String>,
    notes: BTreeMap<usize, NoteId>,
    marks: BTreeMap<usize, Vec<(usize, MarkKind)>>,
    pictures: media::Pictures,
    budget: usize,
}

impl<'a> Reader<'a> {
    fn charge(&mut self, n: usize) -> Result<()> {
        self.budget = self.budget.checked_sub(n).ok_or_else(limit)?;
        Ok(())
    }
    fn piece(&self, cp: usize) -> Piece<'a> {
        let n = self.text.pieces.partition_point(|p| p.start <= cp);
        self.text.pieces.get(n.wrapping_sub(1)).copied().unwrap_or_default()
    }
    fn blocks(&mut self, start: usize, end: usize) -> Result<Blocks> {
        if start > end || end > self.text.units.len() {
            return Err(bad());
        }
        let mut blocks = vec![];
        let mut tables = table::Builder::default();
        let mut cp = start;
        while cp < end {
            self.charge(768)?;
            let units = self.text.units.get(cp..end).ok_or_else(bad)?;
            let len = units.iter().position(|u| matches!(u, 7 | 13)).unwrap_or(units.len());
            let stop = cp + len;
            let at = stop.min(end - 1);
            let term = self.text.units.get(stop).copied().filter(|_| stop < end);
            let fc = *self.text.offsets.get(at).ok_or_else(bad)?;
            let raw = self.pap.at(fc);
            let mut props = raw.get(2..).unwrap_or_default();
            if matches!(props.word(0), 0x6646 | 0x646b) {
                let mut large = self.file.data.get(props.long(2)..).ok_or_else(bad)?;
                let n = take(&mut large, 2)?.word(0) as usize;
                props = take(&mut large, n)?;
            }
            let piece = self.piece(at);
            let group = piece.group;
            self.charge(props.len() + group.len())?;
            let mut pap = Pap::default();
            for (op, v) in sprms(props).chain(sprms(group)).chain(piece.simple) {
                pap.apply(op, v)
            }
            if pap.row {
                tables.end_row(props)?;
            } else {
                let mut p = Paragraph { style: id(raw.word(0)), props: pap.props, list: pap.list, ..Paragraph::default() };
                self.content(&mut p, cp, stop)?;
                let mut mark = Chp::default();
                for (op, v) in sprms(self.chp.at(fc)) {
                    mark.direct(op, v, &self.fonts, &self.styles, &p.style)?
                }
                p.mark = mark.props;
                if pap.table || term == Some(7) {
                    tables.push(p, term == Some(7))
                } else {
                    tables.flush(&mut blocks)?;
                    blocks.push(Arc::new(Block::Paragraph(p)))
                }
            }
            cp = stop + 1;
        }
        tables.flush(&mut blocks)?;
        if blocks.last().and_then(|b| b.as_paragraph()).is_none() {
            blocks.push(Arc::new(Block::Paragraph(Paragraph::default())))
        }
        Ok(blocks)
    }

    fn content(&mut self, p: &mut Paragraph, start: usize, stop: usize) -> Result<()> {
        let mut cp = start;
        let mut previous = None;
        let mut chp = Chp::default();
        let mut revision = None;
        let mut link = None;
        let annotated = self.marks.range(start..=stop).next().is_some();
        let mut offsets = Vec::new();
        self.charge(stop - start)?;
        while cp < stop {
            let fc = *self.text.offsets.get(cp).ok_or_else(bad)?;
            let raw = self.chp.at(fc);
            let piece = self.piece(cp);
            let group = piece.group;
            let key = (raw.as_ptr(), raw.len(), piece.start);
            if previous != Some(key) {
                self.charge(384 + raw.len() + group.len())?;
                previous = Some(key);
                chp = Chp::default();
                for (op, v) in sprms(raw).chain(sprms(group)).chain(piece.simple) {
                    chp.direct(op, v, &self.fonts, &self.styles, &p.style)?
                }
                close(p, &mut revision);
                if let Some(kind) = chp.change.take() {
                    let author = self.authors.get(chp.author).cloned().unwrap_or_default();
                    self.charge(author.len())?;
                    revision = Some((p.text.len(), MarkKind::Revision(Revision { kind, author, date: chp.date.clone() })))
                }
                p.runs.push(Run { len: 0, props: chp.props.clone(), style: chp.style.clone() });
            }
            let units = self.text.units.get(cp..stop).ok_or_else(bad)?;
            let c = char::decode_utf16(units.iter().copied()).next().ok_or_else(bad)?.unwrap_or(char::REPLACEMENT_CHARACTER);
            let mut next = cp + c.len_utf16();
            let before = p.text.len();
            match c {
                '\u{1}' => {
                    if let Some(offset) = chp.pic
                        && let Some(image) = self.pictures.inline(&self.file.data, offset)?
                    {
                        self.charge(512)?;
                        object(p, image)
                    }
                }
                '\u{8}' => {
                    if let Some(picture) = self.pictures.floating.remove(&cp) {
                        object(p, picture)
                    }
                }
                '\u{2}' => {
                    if let Some(note) = self.notes.get(&cp) {
                        object(p, Inline::Note(*note))
                    }
                }
                '\u{b}' => p.text.push('\u{2028}'),
                '\u{c}' => object(p, Inline::PageBreak),
                '\u{e}' => object(p, Inline::ColumnBreak),
                '\u{13}' => {
                    let parsed = fields::parse(units)?;
                    self.budget = self.budget.checked_sub(256 + parsed.consumed).ok_or_else(limit)?;
                    if let Some(value) = parsed.value {
                        object(p, Inline::Field(value));
                    }
                    if let Some(url) = parsed.link {
                        link = Some((before, MarkKind::Link { url, title: String::new() }));
                    }
                    next = cp + parsed.consumed;
                }
                '\u{15}' => close(p, &mut link),
                '\u{1e}' => p.text.push('\u{2011}'),
                '\u{1f}' => p.text.push('\u{ad}'),
                OBJECT => p.text.push(char::REPLACEMENT_CHARACTER),
                '\t' => p.text.push(c),
                _ if !c.is_control() => p.text.push(c),
                _ => (),
            }
            if let Some(run) = p.runs.last_mut() {
                run.len += p.text.len() - before
            }
            if annotated {
                offsets.resize(next - start, before)
            }
            if p.inlines.len() > 16384 {
                return Err(limit());
            }
            cp = next;
        }
        self.charge(p.inlines.len() * 128)?;
        close(p, &mut revision);
        close(p, &mut link);
        let offset = |cp: usize| offsets.get(cp.saturating_sub(start)).copied().unwrap_or(p.text.len());
        for (at, list) in self.marks.range(start..=stop) {
            for (end, kind) in list {
                p.marks.push(Mark { range: offset(*at)..offset((*end).max(*at)), kind: kind.clone() })
            }
        }
        p.normalize();
        Ok(())
    }
}

fn object(p: &mut Paragraph, value: Inline) {
    p.text.push(OBJECT);
    p.inlines.push(value)
}
fn close(p: &mut Paragraph, mark: &mut Option<(usize, MarkKind)>) {
    if let Some((start, kind)) = mark.take() {
        p.marks.push(Mark { range: start..p.text.len(), kind })
    }
}
