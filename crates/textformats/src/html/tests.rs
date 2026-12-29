#![allow(clippy::panic)] // A test fails by panicking.

use super::*;
use rt_document::{Block, Inline, MarkKind, Marker, NoteKind, Paragraph};

fn parse(html: &str) -> Document {
    match read_fragment(html) {
        Ok(doc) => doc,
        Err(e) => panic!("{e}"),
    }
}

fn paragraphs(doc: &Document) -> Vec<&Paragraph> {
    doc.sections[0].blocks.iter().filter_map(|b| b.as_paragraph()).collect()
}

#[test]
fn a_real_page_keeps_its_structure() {
    let doc = parse(
        "<!DOCTYPE html><html><head><title>T</title><style>.red { color: #ff0000 } p { text-align: center }</style></head>\
         <body><h1>Titre</h1><p class=red>Un <b>gras</b> et\n   <a href='https://example.org/'>lien</a><script>x()</script></p>\
         <ul><li>a</li><li>b<ol><li>c</li></ol></li></ul></body></html>",
    );
    assert_eq!(doc.meta.title, "T");
    assert_eq!(doc.plain_text(), "Titre\nUn gras et lien\na\nb\nc");
    let p = paragraphs(&doc);
    assert_eq!(p[0].style.0, "Heading1");
    assert_eq!(p[1].props.alignment, Some(rt_document::Alignment::Center));
    assert!(p[1].runs.iter().any(|r| r.props.bold == Some(true)));
    assert!(p[1].runs.iter().all(|r| r.props.color.is_some()));
    assert!(p[1].marks.iter().any(|m| matches!(&m.kind, MarkKind::Link { url, .. } if url == "https://example.org/")));
    assert_eq!(p.iter().map(|p| p.list.map(|l| l.level)).collect::<Vec<_>>(), [None, None, Some(0), Some(0), Some(1)]);
    assert_eq!(p[3].list.map(|l| l.list), p[4].list.map(|l| l.list));
}

#[test]
fn google_docs_leaves_no_trace() {
    let doc = parse(
        "<meta charset='utf-8'><b style=\"font-weight:normal;\" id=\"docs-internal-guid-1\"><p dir=\"ltr\" style=\"line-height:1.38;margin-top:0pt;margin-bottom:0pt;\">\
         <span style=\"font-size:11pt;font-family:Arial,sans-serif;color:#000000;background-color:transparent;font-weight:400;font-style:normal;text-decoration:none;vertical-align:baseline;white-space:pre-wrap;\">Bonjour </span>\
         <span style=\"font-weight:700;color:#000000;\">monde</span></p></b><br class=\"Apple-interchange-newline\">",
    );
    let p = paragraphs(&doc);
    assert_eq!((doc.plain_text().as_str(), p.len()), ("Bonjour monde", 1));
    let first = &p[0].runs[0].props;
    assert_eq!((first.bold, first.color, first.highlight, first.italic), (None, None, None, None));
    assert_eq!(p[0].runs[1].props.bold, Some(true));
}

#[test]
fn word_lists_and_notes_become_real_ones() {
    let doc = parse(
        "<html xmlns:o='urn:x'><body><!--[if gte mso 9]><xml>junk</xml><![endif]-->\
         <p class=MsoListParagraph style='mso-list:l0 level1 lfo1'><![if !supportLists]><span style='mso-list:Ignore'>1.<span>&nbsp;&nbsp; </span></span><![endif]>Un<o:p></o:p></p>\
         <p class=MsoListParagraph style='mso-list:l0 level1 lfo1'><![if !supportLists]><span style='mso-list:Ignore'>2.</span><![endif]>Deux<a href='#_ftn1' name='_ftnref1'><span>[1]</span></a></p>\
         <p class=MsoNormal><o:p>&nbsp;</o:p></p>\
         <div style='mso-element:footnote-list'><br clear=all><hr><div style='mso-element:footnote' id=ftn1><p class=MsoFootnoteText><a href='#_ftnref1' name='_ftn1'><span>[1]</span></a> La note.</p></div></div></body></html>",
    );
    assert_eq!(doc.plain_text(), "Un\nDeux\n");
    let p = paragraphs(&doc);
    assert_eq!(p[0].list.map(|l| l.list), p[1].list.map(|l| l.list));
    let list = p[0].list.and_then(|l| doc.lists.get(&l.list));
    assert!(matches!(list.map(|l| &l.levels[0].marker), Some(Marker::Number { .. })));
    assert!(matches!(p[1].inlines[..], [Inline::Note(_)]));
    let note: Vec<String> = doc.notes.values().flat_map(|n| &n.blocks).filter_map(|b| b.as_paragraph()).map(|p| p.plain_text()).collect();
    assert_eq!(note, ["La note."]);
}

#[test]
fn libreoffice_footnotes_are_read() {
    let doc = parse(
        "<p>A<a class=\"sdfootnoteanc\" name=\"sdfootnote1anc\" href=\"#sdfootnote1sym\"><sup>1</sup></a></p>\
         <div id=\"sdfootnote1\"><p><a class=\"sdfootnotesym\" name=\"sdfootnote1sym\" href=\"#sdfootnote1anc\">1</a>Pied</p></div>",
    );
    assert_eq!(doc.plain_text(), "A");
    assert_eq!(doc.notes.values().next().map(|n| n.kind), Some(NoteKind::Footnote));
}

#[test]
fn tables_keep_their_spans() {
    let doc = parse(
        "<table border=1><thead><tr><th colspan=2>h</th></tr></thead><tr><td rowspan=2>a</td><td>b</td></tr><tr><td>c</td></tr></table>",
    );
    let Some(Block::Table(t)) = doc.sections[0].blocks.first().map(|b| &**b) else { panic!("no table") };
    let shape: Vec<Vec<(u16, rt_document::CellMerge)>> =
        t.rows.iter().map(|r| r.cells.iter().map(|c| (c.span, c.merge)).collect()).collect();
    use rt_document::CellMerge::{Continue, None as No, Start};
    assert_eq!(shape, [vec![(2, No)], vec![(1, Start), (1, No)], vec![(1, Continue), (1, No)]]);
    assert!(t.rows[0].header && t.props.borders.top.is_some());
    assert!(doc.sections[0].blocks.last().is_some_and(|b| b.as_paragraph().is_some()));
}

#[test]
fn pictures_are_embedded_and_never_fetched() {
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAADCAYAAAC56t6BAAAADklEQVR4nGNgIAz+AwEAH/AE/G2aX8kAAAAASUVORK5CYII=";
    let doc = parse(&format!("<p><img src='data:image/png;base64,{png}' alt='x'><img src='https://example.org/a.png' alt='distante'></p>"));
    let p = paragraphs(&doc)[0];
    assert_eq!(p.plain_text(), "distante");
    let [Inline::Drawing(d)] = &p.inlines[..] else { panic!("no picture") };
    assert_eq!((d.size.width.to_px(), d.size.height.to_px(), d.description.as_str()), (2.0, 3.0, "x"));
    assert_eq!(doc.media.len(), 1);
}

#[test]
fn scripts_links_and_deep_nesting_are_refused() {
    let doc = parse("<p><a href='javascript:alert(1)'>a</a><a href=' data:text/html,x'>b</a></p>");
    assert!(paragraphs(&doc)[0].marks.is_empty());
    for bomb in ["<div>".repeat(100_000), "<b x=1><p>".repeat(10_000), "<table><tr><td>".repeat(10_000)] {
        assert!(matches!(read_fragment(&bomb), Err(Error::TooLarge(_))), "{}", &bomb[..20]);
    }
    let fine = "<div>".repeat(400) + "deep";
    assert_eq!(parse(&fine).plain_text(), "deep");
}

#[test]
fn encodings_and_clipboard_header() {
    let page = b"<meta charset=windows-1252><p>\xe9t\xe9</p>";
    assert_eq!(read(page).ok().map(|d| d.plain_text()).as_deref(), Some("été"));
    let header = "Version:0.9\r\nStartHTML:0001\r\n<html><body><!--StartFragment--><p>x</p><!--EndFragment--></body></html>";
    assert_eq!(parse(header).plain_text(), "x");
}

#[test]
fn what_is_written_is_read_back() {
    let first = crate::rtf::tests::rich();
    let page = String::from_utf8(write(&first).unwrap_or_default()).unwrap_or_default();
    let second = parse(&page);
    assert_eq!(second.plain_text(), first.plain_text(), "{page}");
    assert_eq!((second.meta.title.as_str(), second.meta.author.as_str()), ("Essai « RTF »", "Zoé"));
    let body = |doc: &Document| {
        // Column widths pass through pixels.
        crate::rtf::tests::summary(doc).into_iter().filter(|l| !l.starts_with("grid")).collect::<Vec<_>>()
    };
    let (a, b) = (body(&first), body(&second));
    for (a, b) in a.iter().zip(&b) {
        assert_eq!(a, b, "{page}");
    }
    assert_eq!(a.len(), b.len());
    let third = parse(&String::from_utf8(write(&second).unwrap_or_default()).unwrap_or_default());
    assert_eq!(crate::rtf::tests::summary(&third), crate::rtf::tests::summary(&second));
    let fragment = write_fragment(&first).unwrap_or_default();
    assert!(!fragment.contains("<html") && !fragment.contains("En-tête"));
    assert_eq!(parse(&fragment).plain_text(), first.plain_text());
}

#[test]
fn nested_tables_fit_and_lists_resume() {
    let doc = parse("<ol start=3><li>a</li></ol><table><tr><td><table><tr><td>b</td><td>c</td></tr></table></td><td>d</td></tr></table>");
    let Some(Block::Table(outer)) = doc.sections[0].blocks.get(1).map(|b| &**b) else { panic!("no table") };
    let Some(Block::Table(inner)) = outer.rows[0].cells[0].blocks.first().map(|b| &**b) else { panic!("not nested") };
    assert!(inner.grid.iter().map(|w| w.0).sum::<i64>() <= outer.grid[0].0);
    let page = String::from_utf8(write(&doc).unwrap_or_default()).unwrap_or_default();
    assert!(page.contains("<li value=\"3\""), "{page}");
    assert_eq!(paragraphs(&parse(&page))[0].list.map(|l| l.restart), Some(None));
}
