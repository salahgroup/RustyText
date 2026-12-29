#![allow(clippy::panic)] // A test fails by panicking.

use super::*;
use rt_core::{Color, Length};
use rt_document::{
    Block, CellMerge, CharProps, Document, Inline, ListDef, ListRef, MarkKind, Marker, NoteKind, ParaProps, Paragraph, Table,
};
use std::sync::Arc;

fn parse(source: &[u8]) -> Document {
    match read(source) {
        Ok(doc) => doc,
        Err(e) => panic!("{e}"),
    }
}

fn written(doc: &Document) -> String {
    match write(doc) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(e) => panic!("{e}"),
    }
}

fn paragraphs(doc: &Document) -> Vec<&Paragraph> {
    doc.sections.iter().flat_map(|s| &s.blocks).filter_map(|b| b.as_paragraph()).collect()
}

/// What a round trip must keep: text, resolved formats, styles, lists, marks and tables.
pub(crate) fn summary(doc: &Document) -> Vec<String> {
    fn walk(doc: &Document, blocks: &[Arc<Block>], out: &mut Vec<String>) {
        for block in blocks {
            match &**block {
                Block::Paragraph(p) => {
                    let runs: Vec<String> = p
                        .runs_with_ranges()
                        .map(|(r, run)| {
                            let c = doc.char_format(p, run);
                            format!(
                                "{:?} {} {} b{} i{} u{:?} s{} {:?} {:?} {:?}",
                                &p.text[r],
                                c.font,
                                c.size.to_pt(),
                                c.bold,
                                c.italic,
                                c.underline.style,
                                c.strike,
                                c.color,
                                c.highlight,
                                c.position
                            )
                        })
                        .collect();
                    let f = doc.para_format(p);
                    let marks: Vec<String> = p.marks.iter().map(|m| format!("{:?} {:?}", m.range, m.kind)).collect();
                    out.push(format!(
                        "{} {:?} {runs:?} {marks:?} {:?} {} {} {} {}",
                        p.style.0,
                        doc.list_of(p).map(|l| (l.level, l.restart)),
                        f.alignment,
                        f.indent_start.to_twips(),
                        f.indent_first.to_twips(),
                        f.space_after.to_twips(),
                        f.outline_level
                    ));
                    for inline in &p.inlines {
                        match inline {
                            Inline::Drawing(d) => {
                                out.push(format!("drawing {} {} {}", d.size.width.to_twips(), d.size.height.to_twips(), d.description))
                            }
                            Inline::Note(id) => {
                                let note = &doc.notes[id];
                                out.push(format!("note {:?}", note.kind));
                                walk(doc, &note.blocks, out);
                            }
                            other => out.push(format!("{other:?}")),
                        }
                    }
                }
                Block::Table(t) => {
                    out.push(format!("grid {:?}", t.grid.iter().map(|w| w.to_twips()).collect::<Vec<_>>()));
                    for row in &t.rows {
                        out.push(format!("row {}", row.header));
                        for c in &row.cells {
                            out.push(format!("cell {} {:?} {:?}", c.span, c.merge, c.shading.and_then(|s| s.fill)));
                            if c.merge != CellMerge::Continue {
                                walk(doc, &c.blocks, out);
                            }
                        }
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    for section in &doc.sections {
        out.push(format!("section {} {}", section.page.size.width.to_twips(), section.page.margins.left.to_twips()));
        walk(doc, &section.blocks, &mut out);
        for header in [&section.page.header.default, &section.page.footer.default].into_iter().flatten() {
            out.push("header".into());
            walk(doc, header, &mut out);
        }
    }
    out
}

/// A document with a bit of everything, built from HTML to stay readable.
pub(crate) fn rich() -> Document {
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAADCAYAAAC56t6BAAAADklEQVR4nGNgIAz+AwEAH/AE/G2aX8kAAAAASUVORK5CYII=";
    let html = format!(
        "<h1>Titre é€ 漢 😀</h1><p style='text-align:justify'>Un <b>gras</b>, <i>italique</i>, <u>souligné</u>, <s>barré</s>, \
         <span style='color:#cc0000;font-size:14pt;font-family:Liberation Mono'>rouge</span> <span style='background:#ffff00'>surligné</span>\
         x<sup>2</sup> et <a href='https://example.org/a_(b)' title='bulle'>un lien</a> {{accolades}} \\ fin<br>ligne 2\ttab</p>\
         <ul><li>puce</li><li>autre<ol><li>un</li><li>deux</li></ol></li></ul><ol start='5'><li>cinq</li></ol>\
         <table><tr><th colspan=2 style='background:#dddddd'>en-tête</th></tr><tr><td rowspan=2>haut</td><td>droite</td></tr>\
         <tr><td>bas<table><tr><td>dedans</td><td>aussi</td></tr></table></td></tr></table>\
         <p>image <img src='data:image/png;base64,{png}' alt='un carré' width=40 height=60><br style='page-break-before:always'>après\
         <a href='#sdfootnote1sym'><sup>1</sup></a></p>\
         <div id=sdfootnote1><p>La note <em>ici</em>.</p><p>Deux.</p></div>"
    );
    let mut doc = match crate::html::read_fragment(&html) {
        Ok(doc) => doc,
        Err(e) => panic!("{e}"),
    };
    doc.meta.title = "Essai « RTF »".into();
    doc.meta.author = "Zoé".into();
    let header = Paragraph::styled("En-tête", "Header");
    doc.sections[0].page.header.default = Some(vec![Arc::new(Block::Paragraph(header))]);
    doc
}

#[test]
fn a_rich_document_round_trips() {
    let doc = rich();
    let first = parse(written(&doc).as_bytes());
    assert_eq!(first.meta.title, doc.meta.title);
    assert_eq!(first.meta.author, "Zoé");
    assert_eq!(first.plain_text(), doc.plain_text());
    let text = written(&first);
    let second = parse(text.as_bytes());
    assert_eq!(summary(&first), summary(&second));
    assert_eq!(written(&second), text);
    let all = summary(&first).join("\n");
    for expected in ["Heading1", "note Footnote", "drawing 600 900 un carré", "cell 2 None", "cell 1 Continue", "PageBreak", "header"] {
        assert!(all.contains(expected), "{expected} missing in\n{all}");
    }
}

#[test]
fn formats_survive_the_first_write() {
    let doc = rich();
    let back = parse(written(&doc).as_bytes());
    let text =
        |doc: &Document| summary(doc).into_iter().filter(|l| !l.starts_with("section") && !l.starts_with("grid")).collect::<Vec<_>>();
    for (a, b) in text(&doc).iter().zip(text(&back).iter()) {
        assert_eq!(a, b);
    }
    assert_eq!(text(&doc).len(), text(&back).len());
}

#[test]
fn code_pages_and_unicode_fallbacks() {
    let doc = parse(
        b"{\\rtf1\\ansi\\ansicpg1251\\deff0{\\fonttbl{\\f0\\fcharset204 A;}{\\f1\\fcharset128 B;}{\\f2\\fcharset0 C;}}\
          \\f0 \\'cf\\'f0 \\f1 \\'93\\'fa\\'96\\{ \\f2 \\'e9 \\u233? \\uc2\\u8364 xx!\\uc1 \\u-10179?\\u-8704? {\\upr{a}{\\*\\ud b}}}",
    );
    let text = doc.plain_text();
    assert!(text.starts_with("Пр "), "{text}");
    assert!(text.contains("日") && text.contains("é é €!😀"), "{text}");
    assert_eq!(parse(b"{\\rtf1\\pc \\'82}").plain_text(), "é");
}

#[test]
fn what_word_writes_is_understood() {
    let doc = parse(
        br#"{\rtf1\ansi\deff0{\fonttbl{\f0\froman Times New Roman;}{\f1 Symbol;}}{\colortbl;\red255\green0\blue0;}
{\stylesheet{\ql\fs24 \snext0 Normal;}{\s1\b\fs32 \sbasedon0 \snext0 heading 1;}}
{\*\listtable{\list{\listlevel\levelnfc23{\leveltext\'01\u-3913 ?;}{\levelnumbers;}\f1\fi-360\li720}\listid77}}
{\*\listoverridetable{\listoverride\listid77\listoverridecount0\ls1}}
{\*\generator x;}\paperw11906\paperh16838\margl1134\sectd
\pard\s1\b\fs32 Titre\par
\pard\plain\fs24{\listtext\pard\plain\f1 \'b7\tab}\ls1\ilvl0\fi-360\li720 Puce\par
\pard\trowd\trleft0\clvmgf\cellx2000\cellx4000 \pard\intbl A\cell B\cell \row
\trowd\clvmrg\cellx2000\cellx4000 \pard\intbl\cell C\cell \row
\pard {\field{\*\fldinst HYPERLINK "https://example.org/"}{\fldrslt lien}} {\cf1 rouge} {\field{\*\fldinst PAGE}{\fldrslt 3}}\par
{\*\bkmkstart ici}signet{\*\bkmkend ici}{\v cache}{\deleted efface}\par}"#,
    );
    let p = paragraphs(&doc);
    assert_eq!(doc.plain_text(), "Titre\nPuce\nA\nB\n\nC\nlien rouge 3\nsignetcacheefface");
    assert_eq!((p[0].style.0.as_str(), &p[0].runs[0].props), ("Heading1", &CharProps::default()));
    let list = p[1].list.and_then(|l| doc.lists.get(&l.list));
    assert_eq!(list.map(|l| l.levels[0].marker.clone()), Some(Marker::Bullet("•".into())));
    assert!(p[1].props.indent_start.is_none());
    let Some(Block::Table(t)) = doc.sections[0].blocks.get(2).map(|b| &**b) else { panic!("no table") };
    assert_eq!(t.rows.iter().map(|r| r.cells[0].merge).collect::<Vec<_>>(), [CellMerge::Start, CellMerge::Continue]);
    assert_eq!(t.grid, [Length::twips(2000); 2]);
    assert!(p[2].marks.iter().any(|m| matches!(&m.kind, MarkKind::Link { url, .. } if url == "https://example.org/")));
    assert!(p[2].runs.iter().any(|r| r.props.color == Some(Some(Color::rgb(255, 0, 0)))));
    assert!(matches!(p[2].inlines[..], [Inline::Field(_)]));
    assert!(p[3].marks.iter().any(|m| m.range == (0..6) && matches!(m.kind, MarkKind::Bookmark { .. })));
    assert!(p[3].marks.iter().any(|m| matches!(m.kind, MarkKind::Revision(_))));
    assert_eq!(doc.sections[0].page.margins.left.to_twips(), 1134);
}

#[test]
fn restarts_endnotes_and_comments_round_trip() {
    let mut doc = Document::new();
    let list = crate::build::add_list(&mut doc, ListDef::numbers());
    let note = crate::build::add_note(&mut doc, NoteKind::Endnote, vec![Arc::new(Block::Paragraph(Paragraph::new("fin")))]);
    let item = |text: &str, restart| {
        let p = Paragraph { list: Some(ListRef { list, level: 0, restart }), ..Paragraph::new(text) };
        Arc::new(Block::Paragraph(p))
    };
    let mut marked = Paragraph::new("voici un mot");
    marked.marks.push(rt_document::Mark { range: 6..8, kind: MarkKind::Comment(rt_document::CommentId(1)) });
    crate::build::push_inline(&mut marked, Inline::Note(note), None, &CharProps::default());
    let comment = rt_document::Comment {
        author: "Ana".into(),
        initials: "A".into(),
        date: String::new(),
        blocks: vec![Arc::new(Block::Paragraph(Paragraph::new("à revoir")))],
        parent: None,
        resolved: false,
    };
    doc.comments.insert(rt_document::CommentId(1), Arc::new(comment));
    let indented = Paragraph { props: ParaProps { indent_start: Some(Length::cm(1.0)), ..ParaProps::default() }, ..Paragraph::new("x") };
    doc.sections[0].blocks = vec![
        item("a", None),
        item("b", Some(7)),
        item("c", None),
        Arc::new(Block::Paragraph(marked)),
        Arc::new(Block::Paragraph(indented)),
    ];
    let back = parse(written(&doc).as_bytes());
    let p = paragraphs(&back);
    assert_eq!(p[1].list.and_then(|l| l.restart), Some(7));
    assert_eq!(p[0].list.map(|l| l.list), p[2].list.map(|l| l.list));
    assert_eq!(back.notes.values().next().map(|n| n.kind), Some(NoteKind::Endnote));
    assert_eq!(back.comments.values().next().map(|c| c.author.as_str()), Some("Ana"));
    assert!(p[3].marks.iter().any(|m| m.range == (6..8) && matches!(m.kind, MarkKind::Comment(_))), "{:?}", p[3].marks);
    assert_eq!(p[4].props.indent_start.map(Length::to_twips), Some(567));
}

#[test]
fn hostile_files_give_errors_not_crashes() {
    assert!(read(b"not rtf").is_err());
    assert!(matches!(read(("{\\rtf1".to_owned() + &"{".repeat(100_000)).as_bytes()), Err(rt_core::Error::TooLarge(_))));
    for bad in [
        &b"{\\rtf1"[..],
        b"{\\rtf1 }}}}",
        b"{\\rtf1\\trowd\\cellx-99999999999\\cell\\row",
        b"{\\rtf1\\itap999999 a\\nestcell\\nestrow\\cell\\row}",
        b"{\\rtf1{\\footnote{\\footnote{\\footnote{\\footnote{\\footnote x",
        b"{\\rtf1{\\pict\\pngblip\\bin999999999 ",
        b"{\\rtf1\\ls99999\\ilvl99 a\\par\\u-999999? \\fs-5\\'zz",
        b"{\\rtf1{\\stylesheet{\\s1\\sbasedon2 a;}{\\s2\\sbasedon1 b;}}\\s1 x\\par}",
    ] {
        let _ = read(bad);
    }
    assert_eq!(parse(b"{\\rtf1 ok}trailing garbage").plain_text(), "ok");
}

#[test]
fn tables_built_in_code_are_written() {
    let mut doc = Document::new();
    let table = Table::new(2, 3, Length::cm(15.0));
    doc.sections[0].blocks.insert(0, Arc::new(Block::Table(table)));
    let back = parse(written(&doc).as_bytes());
    let Some(Block::Table(t)) = back.sections[0].blocks.first().map(|b| &**b) else { panic!("no table") };
    assert_eq!((t.rows.len(), t.grid.len(), back.sections[0].blocks.len()), (2, 3, 2));
}
