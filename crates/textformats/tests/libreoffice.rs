//! Files written by LibreOffice 26.8 from `data/libreoffice-source.fodt`.

#![allow(clippy::panic)] // A test fails by panicking.

use rt_document::{Block, CellMerge, Document, Inline, Marker, Paragraph};
use rt_textformats::{html, rtf};

const RTF: &[u8] = include_bytes!("data/libreoffice.rtf");
const HTML: &[u8] = include_bytes!("data/libreoffice.html");

fn paragraphs(doc: &Document) -> Vec<&Paragraph> {
    doc.sections[0].blocks.iter().filter_map(|b| b.as_paragraph()).collect()
}

/// What both exports must give back.
fn check(doc: &Document) {
    let text = doc.plain_text();
    for expected in ["Rapport d’essai : été, cœur, 5 €", "привет, du japonais 日本語.", "Sous-point b", "Titre fusionné", "Après un saut"]
    {
        assert!(text.contains(expected), "{expected} missing in {text}");
    }
    let all = paragraphs(doc);
    let Some(heading) = all.iter().find(|p| p.style.0 == "Heading1") else { panic!("no heading") };
    assert!(heading.list.is_none(), "outline numbering is not a list");
    let levels: Vec<_> = all.iter().filter_map(|p| p.list.map(|l| l.level)).collect();
    assert_eq!(levels, [0, 0, 1, 1, 0, 0]);
    let numbered = all
        .iter()
        .filter_map(|p| p.list)
        .filter(|l| doc.lists.get(&l.list).is_some_and(|d| matches!(d.levels[usize::from(l.level)].marker, Marker::Number { .. })));
    assert_eq!(numbered.count(), 4);
    let Some(table) = doc.sections[0].blocks.iter().find_map(|b| b.as_table()) else { panic!("no table") };
    let shape: Vec<Vec<_>> = table.rows.iter().map(|r| r.cells.iter().map(|c| (c.span, c.merge)).collect()).collect();
    assert_eq!(shape[0], [(3, CellMerge::None)]);
    assert_eq!((shape[1][0], shape[2][0]), ((1, CellMerge::Start), (1, CellMerge::Continue)));
    assert_eq!(doc.notes.len(), 1);
    let note = doc.notes.values().flat_map(|n| &n.blocks).filter_map(|b| b.as_paragraph()).map(Paragraph::plain_text).collect::<String>();
    assert_eq!(note.trim(), "Texte de la note.");
    assert!(doc.sections[0].page.header.default.is_some());
}

#[test]
fn its_rtf_is_read() {
    let Ok(doc) = rtf::read(RTF) else { panic!("unread") };
    check(&doc);
    assert_eq!(doc.media.len(), 1);
    assert!(paragraphs(&doc).iter().any(|p| matches!(p.inlines[..], [Inline::Drawing(_)])));
    assert_eq!(doc.sections[0].page.size.width.to_cm().round(), 21.0);
}

#[test]
fn its_html_is_read() {
    let Ok(doc) = html::read(HTML) else { panic!("unread") };
    check(&doc);
    // The picture is a separate file, which is not loaded.
    assert!(doc.media.is_empty());
}

#[test]
fn a_rewrite_keeps_the_content() {
    for doc in [rtf::read(RTF), html::read(HTML)] {
        let Ok(doc) = doc else { panic!("unread") };
        for again in [rtf::write(&doc).and_then(|b| rtf::read(&b)), html::write(&doc).and_then(|b| html::read(&b))] {
            let Ok(again) = again else { panic!("unread") };
            assert_eq!(again.plain_text(), doc.plain_text());
            check(&again);
            assert!(again.sections[0].blocks.iter().filter(|b| matches!(&***b, Block::Table(_))).count() == 1);
        }
    }
}
