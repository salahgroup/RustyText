#![allow(clippy::panic)] // A test fails by panicking.

use super::*;

/// A ZIP with these members, stored without compression.
fn zip_of(members: &[(&str, &str)]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, content) in members {
        let done = writer.start_file(*name, options).and_then(|()| Ok(std::io::Write::write_all(&mut writer, content.as_bytes())?));
        assert!(done.is_ok());
    }
    match writer.finish() {
        Ok(out) => out.into_inner(),
        Err(e) => panic!("{e}"),
    }
}

fn ole_of(stream: &str) -> Vec<u8> {
    let mut bytes = OLE.to_vec();
    bytes.resize(512, 0);
    bytes.extend(stream.encode_utf16().flat_map(u16::to_le_bytes));
    bytes
}

fn refusal(bytes: &[u8], name: &str) -> String {
    match open(bytes, name) {
        Err(e) => e.to_string(),
        Ok((_, format)) => panic!("{name} opened as {format:?}"),
    }
}

#[test]
fn content_beats_the_name() {
    let odt = zip_of(&[("mimetype", "application/vnd.oasis.opendocument.text"), ("content.xml", "<x/>")]);
    let docx = zip_of(&[("[Content_Types].xml", "<x/>"), ("word/document.xml", "<x/>")]);
    let fodt = b"<?xml version=\"1.0\"?><office:document office:mimetype=\"application/vnd.oasis.opendocument.text\">";
    assert_eq!(detect(&odt, "a.docx"), Some(Format::Odt));
    assert_eq!(detect(&docx, "a.doc"), Some(Format::Docx));
    assert_eq!(detect(fodt, "a.xml"), Some(Format::Fodt));
    assert_eq!(detect(b"{\\rtf1 x}", "a.doc"), Some(Format::Rtf));
    assert_eq!(detect(b"  <!-- c -->\n<!DOCTYPE HTML><p>x", "a.txt"), Some(Format::Html));
    assert_eq!(detect("<html>".encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>().as_slice(), "a"), Some(Format::Html));
    assert_eq!(detect(b"# T\n", "a.MD"), Some(Format::Markdown));
    assert_eq!(detect(b"<p>x</p>", "a.htm"), Some(Format::Html));
    assert_eq!(detect(b"# T\n", "a.odt"), Some(Format::Text));
    assert_eq!(detect(b"a,b\n", "a.csv"), Some(Format::Text));
    assert_eq!(detect(b"", "a.docx"), Some(Format::Docx));
    assert_eq!(detect(b"", "a"), None);
}

#[test]
fn refusals_say_why() {
    // Recognised from the content, then refused by its reader as this one is empty.
    assert_eq!(detect(&ole_of("WordDocument"), "vieux.doc"), Some(Format::Doc));
    assert!(open(&ole_of("WordDocument"), "vieux.doc").is_err());
    let real = include_bytes!("../../doc/tests/grid.doc");
    let Ok((document, format)) = open(real, "grid.doc") else { panic!(".doc not opened") };
    assert_eq!(format, Format::Doc);
    assert!(!document.plain_text().is_empty() && save(&document, Format::Doc).is_err());
    assert!(matches!(open(&ole_of("EncryptedPackage"), "s.docx"), Err(Error::PasswordRequired)));
    assert!(refusal(b"%PDF-1.7", "a.pdf").contains("PDF"));
    assert!(refusal(&zip_of(&[("xl/workbook.xml", "")]), "a.xlsx").contains("Excel"));
    assert!(refusal(&zip_of(&[("a.txt", "")]), "a.zip").contains("no text document"));
    assert!(refusal(b"PK\x03\x04garbage", "a.odt").contains("damaged"));
    assert!(refusal(&[0, 1, 2, 3, 4, 5], "a.bin").contains("binary"));
    assert!(refusal(b"", "rien").contains("unknown"));
}

#[test]
fn text_formats_save_and_reopen() {
    let Ok(doc) = markdown::from_str("# Titre\n\nUn **mot** été.\n") else { panic!("unread") };
    for format in [Format::Rtf, Format::Html, Format::Markdown, Format::Text] {
        let Ok(bytes) = save(&doc, format) else { panic!("{format:?} unsaved") };
        let name = format!("x.{}", format.extension());
        let Ok((back, found)) = open(&bytes, &name) else { panic!("{format:?} unread") };
        assert_eq!((found, back.plain_text().as_str()), (format, "Titre\nUn mot été."));
    }
    assert!(Format::ALL.into_iter().all(|f| Format::from_name(&format!("a.{}", f.extension())) == Some(f)));
    let Ok((empty, _)) = open(b"", "a.txt") else { panic!("empty") };
    assert_eq!(empty.plain_text(), "");
}

/// Office formats go to their own crates; their answer comes back untouched.
#[test]
fn office_formats_are_handed_over() {
    let expected = |r: Result<Document>| match r {
        Ok(_) => String::new(),
        Err(e) => e.to_string(),
    };
    let docx = zip_of(&[("word/document.xml", "<x/>")]);
    assert_eq!(expected(open(&docx, "a.docx").map(|d| d.0)), expected(rt_docx::read(&docx)));
    let odt = zip_of(&[("content.xml", "<x/>")]);
    assert_eq!(expected(open(&odt, "a.odt").map(|d| d.0)), expected(rt_odf::read(&odt)));
}
