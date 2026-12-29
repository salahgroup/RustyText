//! Reading a Word-like file, then saving it without loss.

// A test fails by panicking.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use common::{blocks, find, paragraphs, round_trip, word};
use rt_core::{Color, Length};
use rt_document::*;

fn read() -> Document {
    rt_docx::read(&word::package(false)).unwrap()
}

fn unknowns(p: &Paragraph) -> Vec<&str> {
    p.inlines.iter().filter_map(|i| if let Inline::Unknown { format, .. } = i { Some(format.as_str()) } else { None }).collect()
}

fn kinds(p: &Paragraph) -> Vec<&FieldKind> {
    p.inlines.iter().filter_map(|i| if let Inline::Field(f) = i { Some(&f.kind) } else { None }).collect()
}

#[test]
fn theme_fonts_colours_and_built_in_names_are_resolved() {
    let doc = read();
    let heading = paragraphs(&doc).into_iter().find(|p| p.style == StyleId::heading(1)).unwrap();
    let format = doc.char_format(heading, &heading.runs[0]);
    assert_eq!((format.font.as_str(), format.size), ("Calibri Light", Length::pt(16.0)));
    assert!(format.color.is_some_and(|c| c.b > c.r && c != Color::rgb(0x44, 0x72, 0xc4)));
    assert_eq!(doc.styles.default_char.font.as_deref(), Some("Calibri"));
    assert!(doc.styles.styles.contains_key(&StyleId("Hyperlink".into())));
    assert_eq!(doc.para_format(heading).outline_level, 1);
}

#[test]
fn split_and_nested_fields_become_fields_links_or_markers() {
    let doc = read();
    let p = find(&doc, "Page ");
    assert_eq!(kinds(p).len(), 3);
    assert_eq!(*kinds(p)[0], FieldKind::PageNumber { format: Some(NumberFormat::LowerRoman), offset: 0 });
    assert_eq!(*kinds(p)[1], FieldKind::Date { format: "d MMMM yyyy".into(), fixed: false });
    assert_eq!(*kinds(p)[2], FieldKind::Author);
    assert_eq!(p.plain_text(), "Page i du 29 décembre 2026Claude Dupont«Nom»un lien");
    // A result with several formats stays editable between two markers.
    assert_eq!(unknowns(p), ["docx:field-start", "docx:field-end"]);
    assert!(p.marks.iter().any(|m| matches!(&m.kind, MarkKind::Link { url, .. } if url == "https://example.org/")));

    let first = find(&doc, "Introduction\t");
    assert_eq!(unknowns(first), ["docx:block-sdt-start", "docx:field-start"]);
    assert_eq!(*kinds(first)[0], FieldKind::Reference { bookmark: "_Toc1".into(), page: true });
    assert!(first.marks.iter().any(|m| matches!(&m.kind, MarkKind::Link { url, .. } if url == "#_Toc1")));
}

#[test]
fn numbering_overrides_restart_the_shared_count() {
    let doc = read();
    let list = |t| paragraphs(&doc).into_iter().find(|p| p.text == t).and_then(|p| p.list).unwrap();
    assert_eq!(list("un a").level, 1);
    assert_eq!(list("cinq").list, list("deux").list);
    assert_eq!((list("cinq").restart, list("six").restart), (Some(5), None));
    let def = &doc.lists[&list("un").list];
    assert_eq!(def.levels[1].marker, Marker::Number { format: NumberFormat::LowerLetter, template: "%2)".into() });
}

#[test]
fn table_style_conditions_become_cell_formatting() {
    let doc = read();
    let table = blocks(&doc).into_iter().find_map(Block::as_table).unwrap();
    let cell = |r: usize, c: usize| &table.rows[r].cells[c];
    let fill = |r, c| cell(r, c).shading.and_then(|s| s.fill);
    assert_eq!(fill(0, 1), Some(Color::rgb(0x44, 0x72, 0xc4)));
    assert!(fill(1, 1).is_some() && fill(2, 1).is_none(), "horizontal bands");
    let run = |r, c| cell(r, c).blocks[0].as_paragraph().unwrap().runs[0].props.clone();
    assert_eq!((run(0, 1).bold, run(0, 1).color), (Some(true), Some(Some(Color::WHITE))));
    assert_eq!((run(1, 0).bold, run(1, 1).bold), (Some(true), None));
    assert_eq!((cell(1, 0).merge, cell(2, 0).merge, cell(2, 1).span), (CellMerge::Start, CellMerge::Continue, 2));
    // The skipped column becomes a cell, the old horizontal merge a span.
    assert_eq!((table.rows[3].cells.len(), cell(3, 1).span, table.rows[0].header), (2, 2, true));
    assert!(table.props.borders.inside_horizontal.is_some());
}

#[test]
fn review_marks_comments_and_replies() {
    let doc = read();
    let p = find(&doc, "Suivi");
    let revision = |kind: fn(&RevisionKind) -> bool| {
        p.marks.iter().find_map(|m| match &m.kind {
            MarkKind::Revision(r) if kind(&r.kind) => Some((&p.text[m.range.clone()], r.author.as_str())),
            _ => None,
        })
    };
    assert_eq!(revision(|k| matches!(k, RevisionKind::Insertion)), Some(("ajouté", "Bob")));
    assert_eq!(revision(|k| matches!(k, RevisionKind::Deletion)), Some((" supprimé", "Bob")));
    assert_eq!(revision(|k| matches!(k, RevisionKind::Format(old, _) if old.italic == Some(true))), Some((" mis en forme", "Eve")));
    assert_eq!(unknowns(find(&doc, "commence ici")), ["docx:ppr"]);

    let comments: Vec<_> = doc.comments.values().collect();
    assert_eq!((comments[0].author.as_str(), comments[1].parent, comments[1].resolved), ("Alice", Some(CommentId(0)), true));
    for text in ["commence ici", "finit là"] {
        assert!(find(&doc, text).marks.iter().any(|m| m.kind == MarkKind::Comment(CommentId(0))));
    }
}

#[test]
fn drawings_notes_and_what_is_only_kept() {
    let doc = read();
    let drawings: Vec<&Drawing> = paragraphs(&doc)
        .into_iter()
        .flat_map(|p| &p.inlines)
        .filter_map(|i| if let Inline::Drawing(d) = i { Some(&**d) } else { None })
        .collect();
    assert_eq!(drawings.len(), 3);
    let DrawingKind::TextFrame { blocks, fill, .. } = &drawings[0].kind else { panic!("not a text frame") };
    assert_eq!(blocks[0].as_paragraph().unwrap().text, "Dans la zone de texte");
    assert!(fill.is_some() && matches!(drawings[0].anchor, Anchor::Floating { wrap: Wrap::Square, .. }));
    let DrawingKind::Image { media, crop, .. } = &drawings[1].kind else { panic!("not a picture") };
    assert_eq!((doc.media[media].mime.as_str(), crop.left, crop.top, drawings[1].rotation), ("image/png", 0.1, 0.2, 90.0));
    assert_eq!(drawings[2].size.width, Length::pt(36.0));

    let p = find(&doc, "Société");
    assert_eq!(unknowns(p), ["docx:sdt-start", "docx:sdt-end", "docx:run", "docx:p"]);
    let notes: Vec<_> = doc.notes.values().collect();
    assert_eq!((notes.len(), notes[1].custom.as_deref()), (2, Some("*")));
    assert!(doc.parts.contains_key("word/charts/chart1.xml"));
    assert!(doc.media.keys().all(|m| m.0 == "word/media/red.png"), "only pictures are media");
}

#[test]
fn sections_headers_and_drop_capital() {
    let doc = read();
    assert_eq!(doc.sections.len(), 2);
    let (first, second) = (&doc.sections[0].page, &doc.sections[1].page);
    let text = |b: &Option<Vec<std::sync::Arc<Block>>>| b.as_ref().and_then(|b| b[0].as_paragraph()).map(Paragraph::plain_text);
    assert!(first.first_page_differs);
    assert_eq!(text(&first.header.first).as_deref(), Some("En-tête de première page"));
    assert_eq!(text(&first.footer.default).as_deref(), Some("Pied de page"));
    assert_eq!(second.header.default, None);
    assert_eq!((second.orientation(), second.columns.count, second.number_start), (Orientation::Landscape, 2, Some(3)));
    let cap = find(&doc, "Lettrine");
    assert_eq!(
        (cap.props.drop_cap.map(|c| (c.lines, c.chars)), cap.text.as_str()),
        (Some((3, 1)), "Lettrine en début de section paysage.")
    );
}

#[test]
fn everything_survives_saving() {
    let (_, written) = round_trip(&word::package(false));
    let package = rt_docx::opc::Package::open(&written).unwrap();
    for part in ["word/charts/chart1.xml", "word/theme/theme1.xml"] {
        assert!(package.parts.contains_key(part), "{part}");
    }
    let xml = String::from_utf8_lossy(&package.parts["word/document.xml"]);
    for kept in ["w14:checkbox", "m:oMath", "w:sym", "c:chart", "Table of Contents", "w:pPrChange", "MERGEFIELD Nom", "w:dropCap"] {
        assert!(xml.contains(kept), "{kept}");
    }
    // Saved for the schema validation and the comparison with LibreOffice.
    let out = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"));
    std::fs::write(out.join("word-like.docx"), word::package(false)).unwrap();
    std::fs::write(out.join("word-like-saved.docx"), written).unwrap();
}

#[test]
fn macros_stay_and_keep_the_file_a_docm() {
    let (_, written) = round_trip(&word::package(true));
    let package = rt_docx::opc::Package::open(&written).unwrap();
    assert_eq!(package.parts["word/vbaProject.bin"], b"\xD0\xCF\x11\xE0 not really a macro");
    assert!(package.content_type("word/document.xml").contains("macroEnabled"));
    assert!(package.relationships("word/document.xml").unwrap().iter().any(|r| r.short_kind() == "vbaProject"));
}

#[test]
fn a_docm_saved_as_docx_drops_its_macros() {
    let document = rt_docx::read(&word::package(true)).unwrap();
    let plain = rt_docx::opc::Package::open(&rt_docx::write_as(&document, "docx").unwrap()).unwrap();
    assert!(!plain.parts.contains_key("word/vbaProject.bin"));
    assert!(!plain.content_type("word/document.xml").contains("macroEnabled"));
    assert!(plain.relationships("word/document.xml").unwrap().iter().all(|r| r.short_kind() != "vbaProject"));
    let kept = rt_docx::opc::Package::open(&rt_docx::write_as(&document, "DOCM").unwrap()).unwrap();
    assert!(kept.parts.contains_key("word/vbaProject.bin"));
    assert!(kept.content_type("word/document.xml").contains("macroEnabled"));
}

#[test]
fn what_cannot_be_carried_is_listed() {
    let (_, losses) = rt_docx::read_with_losses(&word::package(false)).unwrap();
    for expected in ["theme", "conditional table style"] {
        assert!(losses.iter().any(|l| l.contains(expected)), "{expected} in {losses:?}");
    }
    let odd = common::minimal(r#"<w:p><w:r><w:rPr><w:em w:val="dot"/></w:rPr><w:t>x</w:t></w:r></w:p>"#);
    assert_eq!(rt_docx::read_with_losses(&odd).unwrap().1, ["w:em in w:rPr"]);
    let cell = "<w:tbl><w:tr><w:sdt><w:sdtContent><w:tc><w:p/></w:tc></w:sdtContent></w:sdt></w:tr></w:tbl>";
    let losses = rt_docx::read_with_losses(&common::minimal(cell)).unwrap().1;
    assert_eq!(losses, ["content control around table rows or cells"]);
}
