//! Hand-written packages that imitate what Word produces, and helpers to compare documents.

#![allow(dead_code)]

use rt_document::{Block, Document, Paragraph};
use std::io::{Cursor, Write};

pub mod word;

pub const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture" xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml" xmlns:w15="http://schemas.microsoft.com/office/word/2012/wordml" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math" xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" mc:Ignorable="w14 w15""#;

pub const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";

pub fn zip(parts: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, bytes) in parts {
        zip.start_file(*name, options).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// `(id, type, target, external)` entries as a relationships part.
pub fn rels(entries: &[(&str, &str, &str, bool)]) -> Vec<u8> {
    let mut out = String::from(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#);
    for (id, kind, target, external) in entries {
        let kind = if kind.contains("://") { kind.to_string() } else { format!("{REL}{kind}") };
        let mode = if *external { r#" TargetMode="External""# } else { "" };
        out.push_str(&format!(r#"<Relationship Id="{id}" Type="{kind}" Target="{target}"{mode}/>"#));
    }
    out.push_str("</Relationships>");
    out.into_bytes()
}

pub fn part(root: &str, inner: &str) -> Vec<u8> {
    format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><{root} {W}>{inner}</{root}>"#).into_bytes()
}

/// A package with only a main document around `body`.
pub fn minimal(body: &str) -> Vec<u8> {
    zip(&[
        ("[Content_Types].xml", content_types("document.main", &[])),
        ("_rels/.rels", rels(&[("rId1", "officeDocument", "word/document.xml", false)])),
        ("word/document.xml", part("w:document", &format!("<w:body>{body}</w:body>"))),
    ])
}

pub fn content_types(main: &str, names: &[&str]) -> Vec<u8> {
    const BASE: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.";
    let main = if main.contains('/') { main.to_string() } else { format!("{BASE}{main}+xml") };
    let mut out = String::from(
        r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/>"#,
    );
    out.push_str(&format!(r#"<Override PartName="/word/document.xml" ContentType="{main}"/>"#));
    for name in names {
        out.push_str(&format!(r#"<Override PartName="/word/{name}.xml" ContentType="{BASE}{name}+xml"/>"#));
    }
    out.push_str("</Types>");
    out.into_bytes()
}

pub fn blocks(document: &Document) -> Vec<&Block> {
    document.sections.iter().flat_map(|s| s.blocks.iter().map(|b| &**b)).collect()
}

pub fn paragraphs(document: &Document) -> Vec<&Paragraph> {
    blocks(document).into_iter().filter_map(Block::as_paragraph).collect()
}

pub fn find<'a>(document: &'a Document, text: &str) -> &'a Paragraph {
    paragraphs(document).into_iter().find(|p| p.plain_text().contains(text)).unwrap_or_else(|| panic!("no paragraph with {text}"))
}

/// Debug form without node identifiers, which change at every reading.
pub fn canonical(document: &Document) -> String {
    let text = format!("{document:?}");
    let mut parts = text.split("NodeId(");
    let mut out = parts.next().unwrap_or_default().to_string();
    for piece in parts {
        out.push_str(piece.split_once(')').map_or("", |p| p.1));
    }
    out
}

/// Reads, writes and reads again; both documents must be the same.
pub fn round_trip(bytes: &[u8]) -> (Document, Vec<u8>) {
    let first = rt_docx::read(bytes).unwrap();
    let written = rt_docx::write(&first).unwrap();
    let second = rt_docx::read(&written).unwrap();
    let (a, b) = (canonical(&first), canonical(&second));
    if a != b {
        let at = a.char_indices().zip(b.chars()).find(|((_, x), y)| x != y).map_or(a.len().min(b.len()), |((i, _), _)| i);
        let around =
            |s: &str| s.chars().skip(s[..s.floor_char_boundary(at)].chars().count().saturating_sub(300)).take(600).collect::<String>();
        panic!("round trip differs:\n{}\n---\n{}", around(&a), around(&b));
    }
    (first, written)
}
