use crate::binary::*;
use rt_core::{Length, NodeId, Result, Size};
use rt_document::*;
use std::collections::BTreeMap;
use std::io::Read;
use std::sync::Arc;

#[derive(Default)]
pub struct Pictures {
    pub floating: BTreeMap<usize, Inline>,
    pub media: BTreeMap<MediaId, Arc<Media>>,
    used: usize,
}

impl Pictures {
    pub fn inline(&mut self, data: &[u8], offset: usize) -> Result<Option<Inline>> {
        let mut b = data.get(offset..).ok_or_else(bad)?;
        let size = b.long(0);
        b = take(&mut b, size)?;
        let len = b.word(4) as usize;
        if len < 46 {
            return Ok(None);
        }
        let dim = |i| Length::twips(i64::from(b.word(i)) * i64::from(b.word(i + 4)) / 1000);
        let size = Size::new(dim(28), dim(30));
        let key = MediaId(format!("doc-{offset}"));
        if !self.media.contains_key(&key) {
            self.charge(b.len())?;
            let mut records = b.get(len..).ok_or_else(bad)?;
            if b.word(6) == 0x66 {
                let n = records.byte(0) as usize;
                take(&mut records, n + 1)?;
            }
            let Some(media) = self.find(records, 0)? else { return Ok(None) };
            self.media.insert(key.clone(), Arc::new(media));
        }
        Ok(Some(Self::drawing(key, size, Anchor::Inline)))
    }
    fn drawing(key: MediaId, size: Size, anchor: Anchor) -> Inline {
        Inline::Drawing(Box::new(Drawing {
            id: NodeId::new(),
            kind: DrawingKind::Image { media: key, crop: Crop::default(), opacity: 1.0 },
            size,
            anchor,
            rotation: 0.,
            flip_horizontal: false,
            flip_vertical: false,
            border: None,
            name: String::new(),
            description: String::new(),
        }))
    }
    fn charge(&mut self, n: usize) -> Result<()> {
        self.used += n;
        if self.used > 64 << 20 { Err(limit()) } else { Ok(()) }
    }
    fn find(&mut self, mut b: &[u8], depth: u8) -> Result<Option<Media>> {
        if depth > 12 {
            return Err(limit());
        }
        while b.len() >= 8 {
            let h = take(&mut b, 8)?;
            let mut v = take(&mut b, h.long(4))?;
            let kind = h.word(2);
            if kind == 0xf007 || h.byte(0) & 15 == 15 {
                if kind == 0xf007 {
                    let len = 36 + v.byte(33) as usize;
                    take(&mut v, len)?;
                }
                if let Some(media) = self.find(v, depth + 1)? {
                    return Ok(Some(media));
                }
                continue;
            }
            let mime = match kind {
                0xf01a => "image/emf",
                0xf01b => "image/wmf",
                0xf01d | 0xf02a => "image/jpeg",
                0xf01e => "image/png",
                _ => continue,
            };
            let instance = h.word(0) >> 4;
            take(&mut v, if matches!(instance, 0x3d5 | 0x217 | 0x46b | 0x6e1 | 0x6e3) { 32 } else { 16 })?;
            let bytes = if kind <= 0xf01b {
                let meta = take(&mut v, 34)?;
                let payload = take(&mut v, meta.long(28))?;
                if meta.byte(32) == 0 {
                    let len = meta.long(0);
                    if len > 16 << 20 {
                        return Err(limit());
                    }
                    self.charge(len)?;
                    let mut out = Vec::new();
                    flate2::read::ZlibDecoder::new(payload).take(len as u64 + 1).read_to_end(&mut out)?;
                    if out.len() != len {
                        return Err(bad());
                    }
                    out
                } else {
                    payload.to_vec()
                }
            } else {
                take(&mut v, 1)?;
                v.to_vec()
            };
            return Ok(Some(Media { mime: mime.into(), bytes }));
        }
        Ok(None)
    }
}

#[derive(Default)]
struct Shapes<'a> {
    stores: Vec<&'a [u8]>,
    pictures: BTreeMap<usize, usize>,
    records: usize,
}

impl<'a> Shapes<'a> {
    // A one-byte story selector precedes each top-level drawing after the drawing group.
    fn walk(&mut self, mut b: &'a [u8], depth: u8) -> Result<()> {
        if depth > 16 {
            return Err(limit());
        }
        let mut shape = None;
        while b.len() >= 8 {
            self.records += 1;
            if self.records > 100_000 {
                return Err(limit());
            }
            let h = take(&mut b, 8)?;
            let v = take(&mut b, h.long(4))?;
            match h.word(2) {
                0xf007 => self.stores.push(v),
                0xf00a => shape = Some(v.long(0)),
                0xf00b => {
                    if let Some(id) = shape {
                        for entry in v.as_chunks::<6>().0.iter().take((h.word(0) >> 4) as usize) {
                            if entry.word(0) & 0x3fff == 260
                                && let Some(index) = entry.long(2).checked_sub(1)
                            {
                                self.pictures.insert(id, index);
                            }
                        }
                    }
                }
                _ if h.byte(0) & 15 == 15 => self.walk(v, depth + 1)?,
                _ => (),
            }
            if depth == 0 && !b.is_empty() {
                take(&mut b, 1)?;
            }
        }
        Ok(())
    }
}

impl Pictures {
    pub fn load_shapes(&mut self, f: &File) -> Result<()> {
        let locations = f.part(40)?;
        let n = plc(locations, 26)?;
        if n == 0 {
            return Ok(());
        }
        if n > 8192 {
            return Err(limit());
        }
        let mut shapes = Shapes::default();
        shapes.walk(f.part(50)?, 0)?;
        for i in 0..n {
            let spa = locations.part(4 * (n + 1) + 26 * i, 26)?;
            let Some(index) = shapes.pictures.get(&spa.long(0)) else { continue };
            let Some(store) = shapes.stores.get(*index) else { continue };
            let key = MediaId(format!("doc-float-{index}"));
            if !self.media.contains_key(&key) {
                let offset = store.long(28);
                let pic = if offset == 0xffff_ffff {
                    store.get(36 + store.byte(33) as usize..).ok_or_else(bad)?
                } else {
                    let data = f.word.get(offset..).ok_or_else(bad)?;
                    data.part(0, data.long(4).checked_add(8).ok_or_else(bad)?)?
                };
                self.charge(pic.len())?;
                let Some(media) = self.find(pic, 0)? else { continue };
                self.media.insert(key.clone(), Arc::new(media));
            }
            let flags = spa.word(20);
            let x = match flags >> 1 & 3 {
                1 => HorizontalFrom::Page,
                2 => HorizontalFrom::Column,
                _ => HorizontalFrom::Margin,
            };
            let y = match flags >> 3 & 3 {
                1 => VerticalFrom::Page,
                2 => VerticalFrom::Paragraph,
                _ => VerticalFrom::Margin,
            };
            let wrap = match flags >> 5 & 15 {
                1 => Wrap::TopAndBottom,
                3 => Wrap::None,
                4 | 5 => Wrap::Tight,
                _ => Wrap::Square,
            };
            let pos = |i| Length::twips(i64::from(spa.long(i) as i32));
            let size = Size::new((pos(12) - pos(4)).abs(), (pos(16) - pos(8)).abs());
            let anchor = Anchor::Floating {
                horizontal: (x, HorizontalAlign::Offset(pos(4))),
                vertical: (y, VerticalAlign::Offset(pos(8))),
                wrap,
                distance: Default::default(),
                behind_text: flags & 0x4000 != 0,
                z: i as i32,
            };
            self.floating.insert(locations.long(i * 4), Self::drawing(key, size, anchor));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn metafiles() -> Result<()> {
        for kind in [0x1a, 0x1b] {
            let mut b = vec![0; 58];
            b[2] = kind;
            b[3] = 0xf0;
            b[4] = 53;
            b[52] = 3;
            b[56] = 254;
            b.extend([1, 2, 3]);
            let m = Pictures::default().find(&b, 0)?.ok_or_else(bad)?;
            assert_eq!(m.bytes, [1, 2, 3]);
            assert_eq!(m.mime, if kind == 26 { "image/emf" } else { "image/wmf" });
        }
        Ok(())
    }
}
