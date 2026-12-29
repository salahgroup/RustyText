//! The fields the model gained for Word: each is read, kept through saving, and written where Word expects it.

// A test fails by panicking.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use common::{blocks, find, minimal, round_trip, word};
use rt_core::Length;
use rt_document::*;

fn table(document: &Document) -> &Table {
    blocks(document).into_iter().find_map(Block::as_table).unwrap()
}

#[test]
fn tracked_paragraph_marks_and_rows() {
    let body = r#"<w:p><w:pPr><w:rPr><w:del w:id="1" w:author="Ann" w:date="2026-01-01T00:00:00Z"/><w:b/></w:rPr></w:pPr><w:r><w:t>joined</w:t></w:r></w:p><w:tbl><w:tr><w:trPr><w:tblHeader/><w:ins w:id="2" w:author="Bo"/></w:trPr><w:tc><w:p/></w:tc></w:tr></w:tbl><w:p/>"#;
    let (doc, _) = round_trip(&minimal(body));
    let p = find(&doc, "joined");
    let mark = p.mark_revision.as_ref().unwrap();
    assert_eq!((mark.kind.clone(), mark.author.as_str(), p.mark.bold), (RevisionKind::Deletion, "Ann", Some(true)));
    assert!(p.inlines.is_empty());
    let row = &table(&doc).rows[0];
    assert_eq!(row.revision.as_ref().map(|r| (&r.kind, r.author.as_str())), Some((&RevisionKind::Insertion, "Bo")));
    assert!(row.header);
}

#[test]
fn a_format_change_remembers_the_character_style() {
    let body = r#"<w:p><w:r><w:rPr><w:b/><w:rPrChange w:id="1" w:author="Ann"><w:rPr><w:rStyle w:val="Strong"/><w:i/></w:rPr></w:rPrChange></w:rPr><w:t>word</w:t></w:r></w:p>"#;
    let mut doc = rt_docx::read(&minimal(body)).unwrap();
    let styles = std::sync::Arc::make_mut(&mut doc.styles);
    styles.styles.insert("Strong".into(), Style::new("Strong", StyleKind::Character));
    let (doc, _) = round_trip(&rt_docx::write(&doc).unwrap());
    let found = find(&doc, "word").marks.iter().find_map(|m| match &m.kind {
        MarkKind::Revision(Revision { kind: RevisionKind::Format(old, style), .. }) => Some((old.italic, style.clone())),
        _ => None,
    });
    assert_eq!(found, Some((Some(true), Some(StyleId("Strong".into())))));
}

#[test]
fn a_floating_table_keeps_its_place() {
    let body = r#"<w:tbl><w:tblPr><w:tblpPr w:leftFromText="180" w:rightFromText="180" w:vertAnchor="text" w:tblpY="1440" w:tblpXSpec="right"/></w:tblPr><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl><w:p/>"#;
    let (doc, _) = round_trip(&minimal(body));
    let position = table(&doc).position.unwrap();
    assert_eq!(position.horizontal, (HorizontalFrom::Column, HorizontalAlign::Right));
    assert_eq!(position.vertical, (VerticalFrom::Paragraph, VerticalAlign::Offset(Length::inches(1.0))));
    assert_eq!((position.distance.left, position.distance.top), (Length::twips(180), Length::ZERO));
    assert!(rt_docx::read_with_losses(&minimal(body)).unwrap().1.is_empty());
}

fn with_settings(compat: &str) -> Vec<u8> {
    let types = common::content_types("document.main", &["settings"]);
    common::zip(&[
        ("[Content_Types].xml", types),
        ("_rels/.rels", common::rels(&[("rId1", "officeDocument", "word/document.xml", false)])),
        ("word/_rels/document.xml.rels", common::rels(&[("rId1", "settings", "settings.xml", false)])),
        ("word/document.xml", common::part("w:document", "<w:body><w:p/></w:body>")),
        ("word/settings.xml", common::part("w:settings", compat)),
    ])
}

#[test]
fn the_compatibility_mode_is_read_and_can_be_changed() {
    let mode = |m: u8| {
        format!(
            r#"<w:compat><w:useFELayout/><w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="{m}"/><w:compatSetting w:name="overrideTableStyleFontSizeAndJustification" w:uri="http://schemas.microsoft.com/office/word" w:val="1"/></w:compat>"#
        )
    };
    for (settings, expected) in [(mode(14), 14), (mode(15), 15), (String::new(), 12)] {
        assert_eq!(round_trip(&with_settings(&settings)).0.settings.compatibility, expected);
    }
    // No settings at all is Word 2007 behaviour too.
    assert_eq!(round_trip(&minimal("<w:p/>")).0.settings.compatibility, 12);
    let mut doc = rt_docx::read(&with_settings(&mode(14))).unwrap();
    doc.settings.compatibility = 15;
    let written = rt_docx::write(&doc).unwrap();
    assert_eq!(rt_docx::read(&written).unwrap().settings.compatibility, 15);
    let package = rt_docx::opc::Package::open(&written).unwrap();
    assert!(String::from_utf8_lossy(&package.parts["word/settings.xml"]).contains("w:useFELayout"));
    assert_eq!(rt_docx::read(&rt_docx::write(&Document::new()).unwrap()).unwrap().settings.compatibility, 15);
}

#[test]
fn carried_parts_live_apart_from_pictures() {
    let (doc, written) = round_trip(&word::package(true));
    assert_eq!(doc.media.len(), 1);
    for part in ["word/vbaProject.bin", "word/theme/theme1.xml", "word/charts/chart1.xml"] {
        assert!(doc.parts.contains_key(part), "{part}");
        assert!(rt_docx::opc::Package::open(&written).unwrap().parts.contains_key(part), "{part}");
    }
}

#[test]
fn the_setting_that_adds_neighbouring_spaces_is_passed_on() {
    let added = |compat: &str| rt_docx::read(&with_settings(compat)).unwrap().meta.custom.contains_key("rt:add-spacing");
    assert!(added("<w:compat><w:doNotUseHTMLParagraphAutoSpacing/></w:compat>"));
    assert!(!added("<w:compat/>") && !added(r#"<w:compat><w:doNotUseHTMLParagraphAutoSpacing w:val="0"/></w:compat>"#));
}

#[test]
fn before_word_2013_a_table_indent_places_the_text() {
    let body = |indent: &str| {
        format!(
            r#"<w:tbl><w:tblPr>{indent}<w:tblCellMar><w:left w:w="300" w:type="dxa"/></w:tblCellMar></w:tblPr><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl><w:p/>"#
        )
    };
    let stated = r#"<w:tblInd w:w="1000" w:type="dxa"/>"#;
    // No settings: Word 2007 behaviour.
    let (old, written) = round_trip(&minimal(&body(stated)));
    assert_eq!(table(&old).props.indent, Length::twips(700));
    let package = rt_docx::opc::Package::open(&written).unwrap();
    assert!(String::from_utf8_lossy(&package.parts["word/document.xml"]).contains(r#"<w:tblInd w:w="1000""#));
    assert_eq!(round_trip(&minimal(&body(""))).0.sections.len(), 1);
    assert_eq!(table(&rt_docx::read(&minimal(&body(""))).unwrap()).props.indent, Length::ZERO);
}

#[test]
fn an_empty_border_element_leaves_the_borders_of_the_style() {
    let body = r#"<w:p><w:pPr><w:pBdr></w:pBdr></w:pPr></w:p><w:p><w:pPr><w:pBdr><w:top w:val="nil"/></w:pBdr></w:pPr></w:p>"#;
    let (doc, _) = round_trip(&minimal(body));
    let borders: Vec<_> = blocks(&doc).iter().filter_map(|b| b.as_paragraph()).map(|p| p.props.borders.is_some()).collect();
    assert_eq!(borders, [false, true]);
}
