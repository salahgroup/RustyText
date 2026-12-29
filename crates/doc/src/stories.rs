use crate::{Reader, binary::*, format::*, styles::numbering};
use rt_core::{Length, Result};
use rt_document::*;
use std::collections::BTreeMap;
use std::sync::Arc;

pub fn strings(mut b: &[u8]) -> Result<Vec<String>> {
    if b.is_empty() {
        return Ok(vec![]);
    }
    let h = take(&mut b, 6)?;
    if h.word(0) != 65535 {
        return Ok(vec![]);
    }
    if h.word(2) > 8192 {
        return Err(limit());
    }
    (0..h.word(2))
        .map(|_| {
            let s = xst(&mut b)?;
            take(&mut b, h.word(4) as usize)?;
            Ok(s)
        })
        .collect()
}

fn bounds(b: &[u8], i: usize, base: usize, len: usize) -> Result<(usize, usize)> {
    let v = b.part(4 * i, 8)?;
    let a = v.long(0);
    let z = v.long(4);
    if a > z || z > len {
        return Err(bad());
    }
    Ok((base + a, base + z))
}
fn bookmark(f: &File, k: usize, i: usize) -> Result<(usize, usize)> {
    let starts = f.part(k)?;
    let n = plc(starts, 4)?;
    if i >= n {
        return Err(bad());
    }
    let j = starts.word((n + 1 + i) * 4) as usize;
    let end = f.part(k + 1)?.part(j * 4, 4)?.long(0);
    Ok((starts.long(i * 4), end))
}

impl Reader<'_> {
    pub fn stories(&mut self, doc: &mut Document) -> Result<()> {
        let f = self.file;
        let dop = f.part(31)?;
        doc.settings.even_odd_headers = dop.byte(0) & 1 != 0;
        doc.settings.track_changes = dop.byte(5) & 128 != 0;
        doc.settings.hyphenate = dop.byte(5) & 16 != 0;
        if dop.word(10) > 0 {
            doc.settings.default_tab = Length::twips(i64::from(dop.word(10)))
        }
        let mut base = 0;
        let mut heads = (0, 0);
        for i in 0..6 {
            let len = f.word.long(76 + 4 * i);
            if len > self.text.units.len() - base {
                return Err(bad());
            }
            match i {
                1 => self.notes(doc, 2, base, len)?,
                2 => heads = (base, len),
                4 => self.comments(doc, base, len)?,
                5 => self.notes(doc, 46, base, len)?,
                _ => (),
            }
            base += len;
        }
        for (i, name) in strings(f.part(21)?)?.into_iter().enumerate() {
            let (a, z) = bookmark(f, 22, i)?;
            self.marks.entry(a).or_default().push((z, MarkKind::Bookmark { name }));
        }
        let sed = f.part(6)?;
        let count = plc(sed, 12)?;
        if count > 1024 {
            return Err(limit());
        }
        let body = f.word.long(76);
        doc.sections.clear();
        let mut start = 0;
        for i in 0..count.max(1) {
            let mut section = Section::default();
            let mut end = body;
            if count != 0 {
                let pos = sed.long((count + 1) * 4 + i * 12 + 2);
                if pos != 0xffff_ffff {
                    let mut b = f.word.get(pos..).ok_or_else(bad)?;
                    let size = take(&mut b, 2)?.word(0) as usize;
                    self.charge(size)?;
                    let properties = take(&mut b, size)?;
                    setup(&mut section, properties);
                    if i == 0 {
                        note_settings(&mut doc.settings, properties)
                    }
                }
                if i + 1 < count {
                    end = sed.long(4 * i + 4)
                }
            }
            if end < start || end > body {
                return Err(bad());
            }
            let stop = if end > start && self.text.units.get(end - 1) == Some(&12) { end - 1 } else { end };
            section.blocks = self.blocks(start, stop)?;
            start = end;
            self.headers(&mut section.page, i, heads)?;
            doc.sections.push(section);
        }
        Ok(())
    }
    fn headers(&mut self, p: &mut PageSetup, i: usize, (base, len): (usize, usize)) -> Result<()> {
        let h = self.file.part(11)?;
        let slots = [
            &mut p.header.even,
            &mut p.header.default,
            &mut p.footer.even,
            &mut p.footer.default,
            &mut p.header.first,
            &mut p.footer.first,
        ];
        for (j, slot) in slots.into_iter().enumerate() {
            let idx = 6 + i * 6 + j;
            if h.len() < idx * 4 + 8 {
                break;
            }
            let (a, z) = bounds(h, idx, base, len)?;
            if z > a {
                *slot = Some(self.blocks(a, z - 1)?)
            }
        }
        Ok(())
    }
    fn notes(&mut self, doc: &mut Document, k: usize, base: usize, len: usize) -> Result<()> {
        let refs = self.file.part(k)?;
        let txt = self.file.part(k + 1)?;
        let n = plc(refs, 2)?;
        if n > 8192 {
            return Err(limit());
        }
        for i in 0..n {
            let (mut a, z) = bounds(txt, i, base, len)?;
            let cp = refs.long(4 * i);
            let id = NoteId(doc.notes.len() as u32 + 1);
            let kind = if k == 2 { NoteKind::Footnote } else { NoteKind::Endnote };
            self.notes.insert(cp, id);
            if self.text.units.get(a) == Some(&2) {
                a += 1
            }
            if self.text.units.get(a) == Some(&9) {
                a += 1
            }
            let note = Note { kind, custom: None, blocks: self.blocks(a, z)? };
            doc.notes.insert(id, Arc::new(note));
        }
        Ok(())
    }
    fn comments(&mut self, doc: &mut Document, base: usize, len: usize) -> Result<()> {
        let f = self.file;
        let refs = f.part(4)?;
        let n = plc(refs, 30)?;
        if n > 8192 {
            return Err(limit());
        }
        let mut owners = f.part(36)?;
        let mut names = vec![];
        while !owners.is_empty() {
            if names.len() > 8192 {
                return Err(limit());
            }
            names.push(xst(&mut owners)?)
        }
        let tags = comment_tags(f.part(37)?)?;
        for i in 0..n {
            let id = CommentId(i as u32 + 1);
            let rec = refs.part((n + 1) * 4 + i * 30, 30)?;
            let author = names.get(rec.word(20) as usize).cloned().unwrap_or_default();
            let initials = rec.part(2, 2 * rec.word(0).min(9) as usize)?.wide();
            let cp = refs.long(4 * i);
            let (start, end) = if let Some(index) = tags.get(&rec.long(26)) { bookmark(f, 42, *index)? } else { (cp, cp) };
            let (a, z) = bounds(f.part(5)?, i, base, len)?;
            let blocks = self.blocks(a, z)?;
            self.marks.entry(start).or_default().push((end, MarkKind::Comment(id)));
            doc.comments.insert(id, Arc::new(Comment { author, initials, date: String::new(), blocks, parent: None, resolved: false }));
        }
        Ok(())
    }
}

fn setup(s: &mut Section, b: &[u8]) {
    let p = &mut s.page;
    let mut restart = false;
    let mut number = 1;
    for (op, v) in sprms(b) {
        let n = v.byte(0);
        let d = Length::twips(i64::from(v.word(0)));
        match op {
            0x3009 => {
                s.start = match n {
                    0 => SectionStart::Continuous,
                    1 => SectionStart::NewColumn,
                    3 => SectionStart::EvenPage,
                    4 => SectionStart::OddPage,
                    _ => SectionStart::NewPage,
                }
            }
            0x300a => p.first_page_differs = n != 0,
            0x500b => p.columns.count = n.min(44) + 1,
            0x900c => p.columns.gap = d,
            0x300e => p.number_format = numbering(n),
            0x3011 => restart = n != 0,
            0x501c => number = u32::from(v.word(0)),
            0x7044 => number = v.long(0) as u32,
            0xb017 => p.header_distance = d,
            0xb018 => p.footer_distance = d,
            0xb01f => p.size.width = d,
            0xb020 => p.size.height = d,
            0xb021 => p.margins.left = d,
            0xb022 => p.margins.right = d,
            0x9023 => p.margins.top = tw(v).abs(),
            0x9024 => p.margins.bottom = tw(v).abs(),
            0xb025 => p.gutter = d,
            0x702b..=0x702e | 0xd234..=0xd237 => {
                let borders = p.borders.get_or_insert(PageBorders { top: None, bottom: None, left: None, right: None, from_text: false });
                match op {
                    0x702b | 0xd234 => borders.top = border(v),
                    0x702c | 0xd235 => borders.left = border(v),
                    0x702d | 0xd236 => borders.bottom = border(v),
                    _ => borders.right = border(v),
                }
            }
            _ => (),
        }
    }
    p.number_start = restart.then_some(number);
}

fn comment_tags(mut b: &[u8]) -> Result<BTreeMap<usize, usize>> {
    let mut tags = BTreeMap::new();
    if !b.is_empty() {
        let h = take(&mut b, 6)?;
        if h.word(2) > 8192 {
            return Err(limit());
        }
        for i in 0..h.word(2) {
            let _ = xst(&mut b)?;
            let extra = take(&mut b, h.word(4) as usize)?;
            tags.insert(extra.long(2), usize::from(i));
        }
    }
    Ok(tags)
}

fn note_settings(settings: &mut Settings, b: &[u8]) {
    for (op, v) in sprms(b) {
        let note = match op {
            0x303c | 0x503f | 0x5040 => &mut settings.footnotes,
            0x303e | 0x5041 | 0x5042 => &mut settings.endnotes,
            _ => continue,
        };
        match op {
            0x303c | 0x303e => {
                note.restart = match v.byte(0) {
                    1 => Restart::EachSection,
                    2 => Restart::EachPage,
                    _ => Restart::Never,
                }
            }
            0x503f | 0x5041 => note.start = u32::from(v.word(0)),
            _ => note.format = numbering(v.byte(0)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restart_notes() {
        let mut s = Settings::default();
        note_settings(&mut s, &[0x3c, 0x30, 2, 0x3f, 0x50, 7, 0, 0x42, 0x50, 3, 0]);
        assert_eq!(s.footnotes.start, 7);
        assert_eq!(s.footnotes.restart, Restart::EachPage);
        assert_eq!(s.endnotes.format, NumberFormat::UpperLetter);
    }
    #[test]
    fn comment_order_follows_tags() -> Result<()> {
        let tags = comment_tags(&[255, 255, 2, 0, 6, 0, 0, 0, 0, 1, 7, 0, 0, 0, 0, 0, 0, 1, 3, 0, 0, 0])?;
        assert_eq!(tags.get(&3), Some(&1));
        assert_eq!(tags.get(&7), Some(&0));
        Ok(())
    }
}
