//! Plain text files: encoding detection and line endings.

use crate::build::{self, MAX_BLOCKS};
use crate::walk::{self, Numbering};
use rt_core::{Error, Result};
use rt_document::{Block, CharProps, Document, Inline, Paragraph};

/// Encoding of a text file.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Encoding {
    #[default]
    Utf8,
    Utf16Le,
    Utf16Be,
    Windows1252,
}

/// End of line of a text file.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum LineEnding {
    #[default]
    Lf,
    CrLf,
    Cr,
}

/// How a text file is laid out, so that it can be saved as it was.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct TextFormat {
    pub encoding: Encoding,
    /// Byte order mark at the start.
    pub bom: bool,
    pub line_ending: LineEnding,
}

/// Guesses the encoding: byte order mark, then zero bytes of UTF-16, then valid UTF-8, else Windows-1252.
pub fn decode(bytes: &[u8]) -> (String, Encoding, bool) {
    let marked = encoding_rs::Encoding::for_bom(bytes);
    let (encoding, skip) = match marked {
        Some((e, n)) if e == encoding_rs::UTF_16LE => (Encoding::Utf16Le, n),
        Some((e, n)) if e == encoding_rs::UTF_16BE => (Encoding::Utf16Be, n),
        Some((_, n)) => (Encoding::Utf8, n),
        None => (guess(bytes), 0),
    };
    let rest = bytes.get(skip..).unwrap_or_default();
    let codec = match encoding {
        Encoding::Utf8 => encoding_rs::UTF_8,
        Encoding::Utf16Le => encoding_rs::UTF_16LE,
        Encoding::Utf16Be => encoding_rs::UTF_16BE,
        Encoding::Windows1252 => encoding_rs::WINDOWS_1252,
    };
    (codec.decode_without_bom_handling(rest).0.into_owned(), encoding, skip > 0)
}

fn guess(bytes: &[u8]) -> Encoding {
    let sample = bytes.get(..bytes.len().min(4096) & !1).unwrap_or_default();
    let zeros = |odd: usize| sample.iter().skip(odd).step_by(2).filter(|&&b| b == 0).count();
    let (even, odd, pairs) = (zeros(0), zeros(1), sample.len() / 2);
    if pairs > 0 && odd * 5 > pairs && even * 20 < pairs {
        Encoding::Utf16Le
    } else if pairs > 0 && even * 5 > pairs && odd * 20 < pairs {
        Encoding::Utf16Be
    } else if std::str::from_utf8(bytes).is_ok() {
        Encoding::Utf8
    } else {
        Encoding::Windows1252
    }
}

/// Reads a text file.
pub fn read(bytes: &[u8]) -> Result<Document> {
    read_with(bytes).map(|(doc, _)| doc)
}

/// Reads a text file and tells how it was written.
pub fn read_with(bytes: &[u8]) -> Result<(Document, TextFormat)> {
    build::check_size(bytes)?;
    let (text, encoding, bom) = decode(bytes);
    let line_ending = match text.find(['\r', '\n']).and_then(|i| text.get(i..)) {
        Some(rest) if rest.starts_with("\r\n") => LineEnding::CrLf,
        Some(rest) if rest.starts_with('\r') => LineEnding::Cr,
        _ => LineEnding::Lf,
    };
    Ok((from_str(&text)?, TextFormat { encoding, bom, line_ending }))
}

/// One paragraph per line; a form feed starts a new page. The end of the last line adds no paragraph.
pub fn from_str(text: &str) -> Result<Document> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let text = text.strip_suffix('\n').unwrap_or(&text);
    if text.bytes().filter(|&b| b == b'\n' || b == 12).count() >= MAX_BLOCKS {
        return Err(Error::TooLarge("too many lines".into()));
    }
    let mut blocks = Vec::new();
    for line in text.split('\n') {
        let mut p = Paragraph::default();
        for (i, part) in line.split('\u{c}').enumerate() {
            if i > 0 {
                build::push_inline(&mut p, Inline::PageBreak, None, &CharProps::default());
            }
            build::push_text(&mut p, part, None, &CharProps::default());
        }
        blocks.push(build::paragraph_block(p));
    }
    let mut doc = Document::new();
    build::set_body(&mut doc, blocks);
    Ok(doc)
}

/// Writes UTF-8 with `\n` at the end of each line.
pub fn write(doc: &Document) -> Result<Vec<u8>> {
    write_with(doc, TextFormat::default())
}

/// Writes in the given layout. Text that Windows-1252 cannot hold is written as UTF-8 with a mark.
pub fn write_with(doc: &Document, format: TextFormat) -> Result<Vec<u8>> {
    let mut text = to_string(doc);
    text.push('\n');
    match format.line_ending {
        LineEnding::Lf => {}
        LineEnding::CrLf => text = text.replace('\n', "\r\n"),
        LineEnding::Cr => text = text.replace('\n', "\r"),
    }
    Ok(encode(&text, format.encoding, format.bom))
}

fn encode(text: &str, encoding: Encoding, bom: bool) -> Vec<u8> {
    let utf16 = |to: fn(u16) -> [u8; 2]| {
        let mark = bom.then_some(0xfeff);
        mark.into_iter().chain(text.encode_utf16()).flat_map(to).collect()
    };
    let utf8 = |bom: bool| [if bom { "\u{feff}".as_bytes() } else { b"" }, text.as_bytes()].concat();
    match encoding {
        Encoding::Utf8 => utf8(bom),
        Encoding::Utf16Le => utf16(u16::to_le_bytes),
        Encoding::Utf16Be => utf16(u16::to_be_bytes),
        Encoding::Windows1252 => {
            let (bytes, _, lost) = encoding_rs::WINDOWS_1252.encode(text);
            if lost { utf8(true) } else { bytes.into_owned() }
        }
    }
}

/// Text of the document with list labels; cells of a row are separated by tabs, notes come at the end.
pub fn to_string(doc: &Document) -> String {
    let mut out = Writer { doc, numbering: Numbering::default(), notes: Vec::new() };
    let mut lines = Vec::new();
    for block in walk::body(doc) {
        out.block(block, &mut lines, 0);
    }
    let mut next = 0;
    while let Some(id) = out.notes.get(next).copied() {
        next += 1;
        let mut note = Vec::new();
        for block in doc.notes.get(&id).into_iter().flat_map(|n| &n.blocks) {
            out.block(block, &mut note, 1);
        }
        lines.push(format!("[{next}] {}", note.join("\n")));
    }
    lines.join("\n")
}

struct Writer<'a> {
    doc: &'a Document,
    numbering: Numbering,
    notes: Vec<rt_document::NoteId>,
}

impl Writer<'_> {
    fn block(&mut self, block: &Block, lines: &mut Vec<String>, depth: usize) {
        match block {
            Block::Paragraph(p) => lines.push(self.paragraph(p, depth == 0)),
            Block::Table(t) if depth <= build::MAX_TABLE_DEPTH => {
                for row in &t.rows {
                    let mut cells = Vec::new();
                    for cell in &row.cells {
                        let mut inner = Vec::new();
                        cell.blocks.iter().for_each(|b| self.block(b, &mut inner, depth + 1));
                        cells.push(inner.join(" "));
                    }
                    lines.push(cells.join("\t"));
                }
            }
            Block::Table(_) => {}
        }
    }

    fn paragraph(&mut self, p: &Paragraph, take_notes: bool) -> String {
        let mut out = String::new();
        if let Some((label, level, _)) = self.numbering.label(self.doc, p) {
            out.push_str(&"\t".repeat(level.into()));
            out.push_str(&label);
            out.push(' ');
        }
        for segment in walk::segments(p).iter().filter(|s| !s.deleted()) {
            match segment.piece {
                walk::Piece::Text(t) => out.extend(t.chars().filter(|&c| c != '\u{ad}').map(|c| if c == '\u{2028}' { '\n' } else { c })),
                walk::Piece::Object(Inline::Field(f)) => out.push_str(&f.result),
                walk::Piece::Object(Inline::Unknown { fallback, .. }) => out.push_str(fallback),
                walk::Piece::Object(Inline::PageBreak) => out.push('\u{c}'),
                walk::Piece::Object(Inline::Note(id)) if take_notes => {
                    self.notes.push(*id);
                    out.push_str(&format!("[{}]", self.notes.len()));
                }
                walk::Piece::Object(_) => {}
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::panic)]
    use super::*;

    fn format(encoding: Encoding, bom: bool, line_ending: LineEnding) -> TextFormat {
        TextFormat { encoding, bom, line_ending }
    }

    #[test]
    fn every_encoding_round_trips() {
        for f in [
            format(Encoding::Utf8, false, LineEnding::Lf),
            format(Encoding::Utf8, true, LineEnding::CrLf),
            format(Encoding::Utf16Le, true, LineEnding::CrLf),
            format(Encoding::Utf16Be, true, LineEnding::Lf),
            format(Encoding::Utf16Le, false, LineEnding::Lf),
            format(Encoding::Windows1252, false, LineEnding::Cr),
        ] {
            let bytes = encode("été “ici” €\n\n\tfin\n", f.encoding, f.bom);
            let bytes = if f.line_ending == LineEnding::Lf {
                bytes
            } else {
                let (text, ..) = decode(&bytes);
                encode(&text.replace('\n', if f.line_ending == LineEnding::Cr { "\r" } else { "\r\n" }), f.encoding, f.bom)
            };
            let Ok((doc, found)) = read_with(&bytes) else { panic!("unread {f:?}") };
            assert_eq!(found, f);
            assert_eq!(doc.plain_text(), "été “ici” €\n\n\tfin");
            assert_eq!(write_with(&doc, f).ok(), Some(bytes), "{f:?}");
        }
    }

    #[test]
    fn form_feeds_and_unencodable_text() {
        let Ok(doc) = read(b"a\x0cb") else { panic!("unread") };
        assert_eq!(write(&doc).ok().as_deref(), Some(&b"a\x0cb\n"[..]));
        let Ok(doc) = from_str("☺") else { panic!("unread") };
        let bytes = write_with(&doc, format(Encoding::Windows1252, false, LineEnding::Lf));
        assert_eq!(bytes.ok(), Some("\u{feff}☺\n".as_bytes().to_vec()));
    }
}
