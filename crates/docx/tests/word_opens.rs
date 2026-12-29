//! What Word checks before it agrees to open a file, and text that damaged files must not lose.

// A test fails by panicking.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use common::{minimal, word};
use rt_document::*;
use rt_docx::opc::Package;
use rt_docx::xml::{Element, parse};
use std::collections::HashSet;
use std::sync::Arc;

fn walk<'a>(e: &'a Element, out: &mut Vec<&'a Element>) {
    out.push(e);
    e.elements().for_each(|c| walk(c, out));
}

/// Every part has a type, every internal relationship a target, every identifier one owner.
fn check(bytes: &[u8]) {
    let package = Package::open(bytes).unwrap();
    let (mut drawings, mut marks) = (HashSet::new(), HashSet::new());
    for (name, data) in &package.parts {
        if name == "[Content_Types].xml" {
            continue;
        }
        assert!(!package.content_type(name).is_empty(), "no content type: {name}");
        for r in package.relationships(name).unwrap().iter().filter(|r| !r.external) {
            assert!(package.parts.contains_key(&r.target), "{name} points to nothing: {}", r.target);
        }
        if !name.starts_with("word/") || !name.ends_with(".xml") || name.contains("theme") || name.contains("charts") {
            continue;
        }
        let root = parse(data, name).unwrap();
        let mut all = Vec::new();
        walk(&root, &mut all);
        for e in all {
            if e.name == "wp:docPr" {
                assert!(drawings.insert(e.attr("id").unwrap().to_owned()), "docPr twice in {name}");
            }
            if matches!(e.name.as_str(), "w:bookmarkStart" | "w:ins" | "w:del" | "w:rPrChange" | "w:pPrChange") {
                assert!(marks.insert(e.attr("w:id").unwrap().to_owned()), "{} id twice in {name}", e.name);
            }
        }
        let text = String::from_utf8_lossy(data);
        if root.name.starts_with("w:") && (text.contains("<w14:") || text.contains(" w14:")) {
            assert!(root.attr("mc:Ignorable").is_some_and(|i| i.contains("w14")), "w14 not ignorable in {name}");
        }
    }
}

#[test]
fn saved_files_are_consistent() {
    for bytes in [word::package(false), word::package(true), include_bytes!("data/libreoffice.docx").to_vec()] {
        check(&rt_docx::write(&rt_docx::read(&bytes).unwrap()).unwrap());
    }
}

#[test]
fn what_an_editor_may_leave_behind_is_not_written() {
    let mark = |range, kind| Mark { range, kind };
    let bookmark = || MarkKind::Bookmark { name: "twice".into() };
    let mut p = Paragraph::new("abcdef");
    p.marks = vec![mark(0..1, bookmark()), mark(3..4, bookmark()), mark(0..6, MarkKind::Comment(CommentId(9)))];
    p.list = Some(ListRef { list: ListId(77), level: 0, restart: None });
    let mut doc = Document::new();
    doc.sections[0].blocks = vec![Arc::new(Block::Paragraph(p))];
    let written = rt_docx::write(&doc).unwrap();
    check(&written);
    let package = Package::open(&written).unwrap();
    let text = String::from_utf8_lossy(&package.parts["word/document.xml"]);
    assert_eq!(text.matches("<w:bookmarkStart").count(), 1);
    assert!(!text.contains("comment") && !text.contains("w:numPr"), "{text}");
    assert!(String::from_utf8_lossy(&package.parts["docProps/app.xml"]).contains("RustyText"));
    assert!(package.parts.contains_key("word/fontTable.xml"));
}

#[test]
fn a_field_never_closed_hides_nothing() {
    let body = r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:t>still here</w:t></w:r></w:p><w:p><w:r><w:t>and here</w:t></w:r></w:p>"#;
    assert_eq!(rt_docx::read(&minimal(body)).unwrap().plain_text(), "still here\nand here");
}

#[test]
fn a_pasted_copy_gets_its_own_identifiers() {
    let body = r#"<w:p><w:pPr><w:pPrChange w:id="5" w:author="a"><w:pPr/></w:pPrChange></w:pPr><w:r><w:t>x</w:t></w:r></w:p>"#;
    let mut doc = rt_docx::read(&minimal(body)).unwrap();
    let copy = doc.sections[0].blocks[0].clone();
    doc.sections[0].blocks.push(copy);
    check(&rt_docx::write(&doc).unwrap());
}

#[test]
fn newer_namespaces_are_announced_in_headers_too() {
    let mut root = Element::new("w:hdr");
    root.push(Element::new("w14:checkbox"));
    let xml = String::from_utf8(rt_docx::xml::document(root)).unwrap();
    assert!(xml.contains(r#"mc:Ignorable="w14""#) && xml.contains("xmlns:mc="), "{xml}");
}
