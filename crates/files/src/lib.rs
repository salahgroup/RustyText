//! Opens and saves any supported file: recognises the format from the content first, then from the name.

#[cfg(test)]
mod tests;

use rt_core::{Error, Result};
use rt_document::Document;
use rt_textformats::{html, markdown, rtf, text};
use std::io::Cursor;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Format {
    Odt,
    Fodt,
    Docx,
    /// Word 97-2003, read only.
    Doc,
    Rtf,
    Html,
    Markdown,
    Text,
}

impl Format {
    /// Every format that opens and saves.
    pub const ALL: [Self; 7] = [Self::Odt, Self::Fodt, Self::Docx, Self::Rtf, Self::Html, Self::Markdown, Self::Text];

    /// The extension to give a saved file.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Odt => "odt",
            Self::Fodt => "fodt",
            Self::Docx => "docx",
            Self::Doc => "doc",
            Self::Rtf => "rtf",
            Self::Html => "html",
            Self::Markdown => "md",
            Self::Text => "txt",
        }
    }

    /// The format a file name announces.
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match extension(name)?.as_str() {
            "odt" | "ott" => Self::Odt,
            "fodt" => Self::Fodt,
            "docx" | "docm" | "dotx" | "dotm" => Self::Docx,
            "doc" | "dot" => Self::Doc,
            "rtf" => Self::Rtf,
            "html" | "htm" | "xhtml" | "xht" => Self::Html,
            "md" | "markdown" | "mdown" | "mkd" => Self::Markdown,
            "txt" | "text" | "log" => Self::Text,
            _ => return None,
        })
    }
}

fn extension(name: &str) -> Option<String> {
    let file = name.rsplit(['/', '\\']).next()?;
    file.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase())
}

/// What the content alone says.
enum Content {
    Known(Format),
    /// Recognised but not openable, with the reason to give.
    Refused(&'static str),
    Encrypted,
    Text,
    Unknown,
}

const OLE: &[u8] = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1";

/// Looks for a UTF-16 name in the directory of an OLE compound file.
fn has_stream(bytes: &[u8], name: &str) -> bool {
    let wanted: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    bytes.windows(wanted.len()).any(|w| w == wanted)
}

fn ole(bytes: &[u8]) -> Content {
    if has_stream(bytes, "EncryptedPackage") {
        Content::Encrypted
    } else if has_stream(bytes, "WordDocument") {
        Content::Known(Format::Doc)
    } else {
        Content::Refused("old Microsoft Office file (spreadsheet, presentation or other), which is not a text document")
    }
}

/// Tells ODT and DOCX from other archives, reading only their list of members.
fn archive(bytes: &[u8]) -> Content {
    // OpenDocument puts its type first and uncompressed.
    let declared = bytes.get(30..).filter(|r| r.starts_with(b"mimetype")).and_then(|r| r.get(8..80.min(r.len())));
    let declared = declared.map(|d| String::from_utf8_lossy(d).into_owned()).unwrap_or_default();
    let text = "application/vnd.oasis.opendocument.text";
    if declared.starts_with(text) {
        return Content::Known(Format::Odt);
    }
    if declared.starts_with("application/vnd.oasis.opendocument.") {
        return Content::Refused("OpenDocument spreadsheet, presentation or drawing: only text documents open here");
    }
    let Ok(zip) = zip::ZipArchive::new(Cursor::new(bytes)) else {
        return Content::Refused("damaged or unreadable ZIP archive");
    };
    let has = |name: &str| zip.index_for_name(name).is_some();
    if has("word/document.xml") || has("word/document2.xml") {
        Content::Known(Format::Docx)
    } else if has("content.xml") {
        Content::Known(Format::Odt)
    } else if has("xl/workbook.xml") || has("ppt/presentation.xml") {
        Content::Refused("Excel or PowerPoint file, which is not a text document")
    } else {
        Content::Refused("ZIP archive that holds no text document")
    }
}

/// The start of a text, without byte order mark or white space, in lower case.
fn head(bytes: &[u8]) -> String {
    let (start, ..) = text::decode(bytes.get(..bytes.len().min(4096) & !1).unwrap_or_default());
    let start = if bytes.len() < 2 { String::from_utf8_lossy(bytes).into_owned() } else { start };
    start.trim_start().to_ascii_lowercase()
}

fn markup(head: &str) -> Option<Format> {
    let mut rest = head;
    // Comments and an XML declaration may come first.
    loop {
        rest = rest.trim_start();
        let end = if rest.starts_with("<!--") {
            "-->"
        } else if rest.starts_with("<?") {
            "?>"
        } else {
            break;
        };
        rest = rest.split_once(end).map_or("", |(_, r)| r);
    }
    if head.contains("<office:document") && head.contains("opendocument.text") {
        return Some(Format::Fodt);
    }
    let html = ["<!doctype html", "<html", "<head", "<body"];
    html.iter().any(|tag| rest.starts_with(tag)).then_some(Format::Html)
}

fn looks_binary(bytes: &[u8]) -> bool {
    let sample = bytes.get(..bytes.len().min(8192) & !1).filter(|s| !s.is_empty()).unwrap_or(bytes);
    // Counted once decoded, so that UTF-16 text is not taken for binary.
    let (decoded, ..) = text::decode(sample);
    let controls =
        decoded.chars().filter(|&c| c.is_control() && !matches!(c, '\t' | '\n' | '\r' | '\u{c}' | '\u{1b}' | '\u{80}'..='\u{9f}')).count();
    controls * 100 > decoded.chars().count()
}

fn sniff(bytes: &[u8]) -> Content {
    const FOREIGN: [(&[u8], &str); 6] = [
        (b"%PDF-", "PDF file, which cannot be edited as a text document"),
        (b"\x89PNG", "picture (PNG), not a document: insert it into a document instead"),
        (b"\xff\xd8\xff", "picture (JPEG), not a document: insert it into a document instead"),
        (b"GIF8", "picture (GIF), not a document: insert it into a document instead"),
        (b"\x1f\x8b", "compressed file (gzip): decompress it first"),
        (b"\x7fELF", "program file, not a document"),
    ];
    if bytes.starts_with(b"{\\rtf") {
        Content::Known(Format::Rtf)
    } else if bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06") {
        archive(bytes)
    } else if bytes.starts_with(OLE) {
        ole(bytes)
    } else if let Some((_, reason)) = FOREIGN.iter().find(|(magic, _)| bytes.starts_with(magic)) {
        Content::Refused(reason)
    } else if bytes.is_empty() {
        Content::Unknown
    } else if let Some(format) = markup(&head(bytes)) {
        Content::Known(format)
    } else if looks_binary(bytes) {
        Content::Refused("unknown binary file")
    } else {
        Content::Text
    }
}

/// The format to read a file with, or `None` when it cannot be opened.
pub fn detect(bytes: &[u8], name: &str) -> Option<Format> {
    match sniff(bytes) {
        Content::Known(format) => Some(format),
        // Text can be Markdown, HTML without its usual start, or anything else: the name decides.
        Content::Text => match Format::from_name(name) {
            Some(format @ (Format::Html | Format::Markdown)) => Some(format),
            _ => Some(Format::Text),
        },
        Content::Unknown => Format::from_name(name),
        Content::Refused(_) | Content::Encrypted => None,
    }
}

/// Opens a file from its bytes; `name` helps when the content does not say enough.
pub fn open(bytes: &[u8], name: &str) -> Result<(Document, Format)> {
    if bytes.len() > rt_textformats::MAX_INPUT {
        return Err(Error::TooLarge(format!("{name} is larger than {} MiB", rt_textformats::MAX_INPUT >> 20)));
    }
    let Some(format) = detect(bytes, name) else {
        return Err(match sniff(bytes) {
            Content::Encrypted => Error::PasswordRequired,
            Content::Refused(reason) => Error::Unsupported(format!("{name}: {reason}")),
            _ => Error::Unsupported(format!("{name}: unknown kind of file")),
        });
    };
    // An empty file of any kind is an empty document.
    if bytes.is_empty() {
        return Ok((Document::new(), format));
    }
    let doc = match format {
        Format::Odt | Format::Fodt => rt_odf::read(bytes),
        Format::Docx => rt_docx::read(bytes),
        Format::Doc => rt_doc::read(bytes),
        Format::Rtf => rtf::read(bytes),
        Format::Html => html::read(bytes),
        Format::Markdown => markdown::read(bytes),
        Format::Text => text::read(bytes),
    }?;
    Ok((doc, format))
}

/// Writes a document in the given format.
///
/// `Fodt` is refused: `rt-odf` has no function that writes the flat form yet.
pub fn save(doc: &Document, format: Format) -> Result<Vec<u8>> {
    save_as(doc, format, "")
}

/// [`save`], for a file of this name: a `.docm` or a template stays one.
pub fn save_as(doc: &Document, format: Format, name: &str) -> Result<Vec<u8>> {
    match format {
        Format::Odt => rt_odf::write(doc),
        Format::Fodt => Err(Error::Unsupported("saving as flat OpenDocument (.fodt)".into())),
        Format::Doc => Err(Error::Unsupported("saving as Word 97-2003 (.doc): save as DOCX".into())),
        Format::Docx => rt_docx::write_as(doc, &extension(name).unwrap_or_default()),
        Format::Rtf => rtf::write(doc),
        Format::Html => html::write(doc),
        Format::Markdown => markdown::write(doc),
        Format::Text => text::write(doc),
    }
}
