use rt_core::{Error, Result};
use std::io::{Cursor, Read};

pub fn bad() -> Error {
    Error::invalid("WordDocument", "invalid offset or record length")
}
pub fn limit() -> Error {
    Error::TooLarge("Word document complexity".into())
}

pub trait Bytes {
    fn part(&self, i: usize, n: usize) -> Result<&[u8]>;
    fn byte(&self, i: usize) -> u8;
    fn word(&self, i: usize) -> u16;
    fn long(&self, i: usize) -> usize;
    fn wide(&self) -> String;
}
impl Bytes for [u8] {
    fn part(&self, i: usize, n: usize) -> Result<&[u8]> {
        self.get(i..).and_then(|b| b.get(..n)).ok_or_else(bad)
    }
    fn byte(&self, i: usize) -> u8 {
        self.get(i).copied().unwrap_or_default()
    }
    fn word(&self, i: usize) -> u16 {
        self.part(i, 2).map_or(0, |b| u16::from_le_bytes([b.byte(0), b.byte(1)]))
    }
    fn long(&self, i: usize) -> usize {
        self.part(i, 4).map_or(0, |b| u32::from(b.word(0)) as usize | ((b.word(2) as usize) << 16))
    }
    fn wide(&self) -> String {
        String::from_utf16_lossy(&self.as_chunks::<2>().0.iter().copied().map(u16::from_le_bytes).collect::<Vec<_>>())
    }
}

pub fn take<'a>(b: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    let (v, rest) = b.split_at_checked(n).ok_or_else(bad)?;
    *b = rest;
    Ok(v)
}
pub fn xst(b: &mut &[u8]) -> Result<String> {
    let n = take(b, 2)?.word(0) as usize;
    if n > 1024 {
        return Err(limit());
    }
    Ok(take(b, 2 * n)?.wide())
}

pub struct File {
    pub word: Vec<u8>,
    pub table: Vec<u8>,
    pub data: Vec<u8>,
    pub summary: Vec<u8>,
}

fn stream(c: &mut cfb::CompoundFile<Cursor<&[u8]>>, name: &str, max: usize) -> Result<Vec<u8>> {
    let mut s = c.open_stream(name)?;
    if s.len() > max as u64 {
        return Err(limit());
    }
    let mut v = vec![0; s.len() as usize];
    s.read_exact(&mut v)?;
    Ok(v)
}

impl File {
    pub fn open(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > 64 << 20 {
            return Err(limit());
        }
        let mut c = cfb::CompoundFile::open(Cursor::new(bytes)).map_err(|e| Error::invalid("CFB", e))?;
        if c.is_stream("EncryptedPackage") {
            return Err(Error::PasswordRequired);
        }
        let word = stream(&mut c, "WordDocument", bytes.len())?;
        let flags = word.word(10);
        if flags & 0x8100 != 0 {
            return Err(Error::PasswordRequired);
        }
        if word.word(0) == 0xa5dc || word.word(2) < 0xc1 && word.len() >= 32 {
            return Err(Error::Unsupported("Word 6/95 (pre-97)".into()));
        }
        if word.word(0) != 0xa5ec || word.word(32) != 14 || word.word(62) != 22 || word.len() < 418 {
            return Err(bad());
        }
        let table = stream(&mut c, if flags & 512 != 0 { "1Table" } else { "0Table" }, bytes.len())?;
        let data = if c.is_stream("Data") { stream(&mut c, "Data", bytes.len())? } else { vec![] };
        let name = "\u{5}SummaryInformation";
        let summary = if c.is_stream(name) { stream(&mut c, name, 1 << 20)? } else { vec![] };
        Ok(Self { word, table, data, summary })
    }
    pub fn offset(&self, id: usize) -> usize {
        self.word.long(154 + 8 * id)
    }
    pub fn part(&self, id: usize) -> Result<&[u8]> {
        if id >= self.word.word(152) as usize {
            return Ok(&[]);
        }
        let len = self.word.long(158 + 8 * id);
        if len == 0 {
            return Ok(&[]);
        }
        self.table.part(self.offset(id), len)
    }
    pub fn text(&self) -> Result<Text<'_>> {
        let mut clx = self.part(33)?;
        let mut groups = Vec::new();
        while clx.first() == Some(&1) {
            let n = take(&mut clx, 3)?.word(1) as usize;
            if groups.len() >= 32768 {
                return Err(limit());
            }
            groups.push(take(&mut clx, n)?);
        }
        if clx.first() != Some(&2) {
            return Err(bad());
        }
        let n = take(&mut clx, 5)?.long(1);
        let pieces = take(&mut clx, n)?;
        let count = plc(pieces, 8)?;
        let mut text = Text::default();
        for i in 0..count {
            let start = pieces.long(i * 4);
            let end = pieces.long(i * 4 + 4);
            if end > 4_000_000 {
                return Err(limit());
            }
            if start != text.units.len() || end <= start {
                return Err(bad());
            }
            let p = pieces.part((count + 1) * 4 + i * 8, 8)?;
            let raw = p.long(2);
            let fc = raw & 0x3fff_ffff;
            let size = end - start;
            let prm = p.word(6);
            let group = if prm & 1 != 0 { *groups.get((prm >> 1) as usize).ok_or_else(bad)? } else { &[] };
            let simple =
                if prm & 1 == 0 { simple_op((prm >> 1) as u8 & 127).map(|op| (op, p.get(7..8).unwrap_or_default())) } else { None };
            text.pieces.push(Piece { start, group, simple });
            if raw & 0x4000_0000 != 0 {
                let pos = fc / 2;
                let b = self.word.part(pos, size)?;
                let (s, _) = encoding_rs::WINDOWS_1252.decode_without_bom_handling(b);
                // FcCompressed excludes three extensions from the Windows code page.
                text.units.extend(s.encode_utf16().zip(b).map(|(u, byte)| match byte {
                    0x80 | 0x8e | 0x9e => u16::from(*byte),
                    _ => u,
                }));
                text.offsets.extend(pos..pos + size);
            } else {
                let b = self.word.part(fc, size * 2)?;
                text.units.extend(b.as_chunks::<2>().0.iter().copied().map(u16::from_le_bytes));
                text.offsets.extend((fc..fc + size * 2).step_by(2));
            }
        }
        if self.word.long(76) > text.units.len() || text.units.is_empty() {
            return Err(bad());
        }
        Ok(text)
    }
}

#[derive(Default)]
pub struct Text<'a> {
    pub units: Vec<u16>,
    pub offsets: Vec<usize>,
    pub pieces: Vec<Piece<'a>>,
}
// [MS-DOC] 2.9.215 Prm0 uses a compact index, not a SPRM opcode.
fn simple_op(i: u8) -> Option<u16> {
    Some(match i {
        5 => 0x2461,
        7..=9 => 0x2405 + u16::from(i - 7),
        12 => 0x260a,
        0x18 => 0x2416,
        0x19 => 0x2417,
        0x2c => 0x242a,
        0x33 => 0x2431,
        0x41 => 0x0800,
        0x42 => 0x0801,
        0x4d => 0x2a0c,
        0x55..=0x5c => 0x0835 + u16::from(i - 0x55),
        0x5e => 0x2a3e,
        0x62 => 0x2a42,
        0x68 => 0x2a48,
        0x73 => 0x2a53,
        0x78 => 0x2640,
        _ => return None,
    })
}
#[derive(Clone, Copy, Default)]
pub struct Piece<'a> {
    pub simple: Option<(u16, &'a [u8])>,
    pub start: usize,
    pub group: &'a [u8],
}

pub fn plc(bytes: &[u8], width: usize) -> Result<usize> {
    if bytes.is_empty() {
        return Ok(0);
    }
    let n = bytes.len().checked_sub(4).ok_or_else(bad)?;
    if !n.is_multiple_of(width + 4) {
        return Err(bad());
    }
    if n / (width + 4) > 100_000 {
        return Err(limit());
    }
    Ok(n / (width + 4))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixed_pieces() -> Result<()> {
        let mut word = vec![0; 450];
        word[76] = 5;
        word[152] = 34;
        word[422] = 33;
        word.extend([0x93, 0xe9, 0x94, 0x3d, 0xd8, 0x00, 0xde]);
        let table = vec![2, 28, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 5, 0, 0, 0, 0, 0, 132, 3, 0, 64, 0, 0, 0, 0, 197, 1, 0, 0, 0, 0];
        let mut table = table;
        table[23] = 0xaa;
        table[24] = 1;
        let f = File { word, table, data: vec![], summary: vec![] };
        let t = f.text()?;
        assert_eq!(String::from_utf16_lossy(&t.units), "“é”😀");
        assert_eq!(t.pieces[0].simple, Some((0x0835, &[1][..])));
        assert_eq!(t.offsets, [450, 451, 452, 453, 455]);
        Ok(())
    }
}
