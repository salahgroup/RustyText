//! ISO 29500 strict files: other namespaces, units written with their names.

// A test fails by panicking.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use common::{content_types, find, zip};
use rt_core::Length;
use rt_document::Alignment;

fn strict() -> Vec<u8> {
    let document = r#"<w:document xmlns:w="http://purl.oclc.org/ooxml/wordprocessingml/main" xmlns:r="http://purl.oclc.org/ooxml/officeDocument/relationships" w:conformance="strict"><w:body><w:p><w:pPr><w:spacing w:before="12pt"/><w:ind w:start="1cm"/><w:jc w:val="end"/></w:pPr><w:r><w:rPr><w:sz w:val="14pt"/><w:w w:val="150%"/></w:rPr><w:t>Strict</w:t></w:r></w:p><w:sectPr><w:pgSz w:w="210mm" w:h="297mm"/></w:sectPr></w:body></w:document>"#;
    let rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://purl.oclc.org/ooxml/officeDocument/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    zip(&[
        ("[Content_Types].xml", content_types("document.main", &[])),
        ("_rels/.rels", rels.into()),
        ("word/document.xml", document.into()),
    ])
}

#[test]
fn strict_files_are_read_and_saved_as_transitional() {
    let first = rt_docx::read(&strict()).unwrap();
    let p = find(&first, "Strict");
    assert_eq!((p.props.space_before, p.props.alignment), (Some(Length::pt(12.0)), Some(Alignment::End)));
    assert_eq!((p.runs[0].props.size, p.runs[0].props.scale), (Some(Length::pt(14.0)), Some(1.5)));
    assert_eq!(first.sections[0].page.size.width, Length::mm(210.0));
    let written = rt_docx::write(&first).unwrap();
    let package = rt_docx::opc::Package::open(&written).unwrap();
    assert!(!String::from_utf8_lossy(&package.parts["word/document.xml"]).contains("purl.oclc.org"));
    let second = rt_docx::read(&written).unwrap();
    assert_eq!(find(&second, "Strict").runs, p.runs);
}
