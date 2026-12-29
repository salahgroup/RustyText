//! Documents built in the application, or read from another format, then saved as `.docx`.

// A test fails by panicking.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use common::{blocks, find, round_trip};
use rt_core::{Color, Length, Size};
use rt_document::*;
use std::sync::Arc;

fn paragraph(p: Paragraph) -> Arc<Block> {
    Arc::new(Block::Paragraph(p))
}

fn with_inline(before: &str, inline: Inline) -> Paragraph {
    let mut p = Paragraph::new(&format!("{before}{OBJECT}"));
    p.inlines.push(inline);
    p
}

fn marked(text: &str, range: std::ops::Range<usize>, kind: MarkKind) -> Paragraph {
    Paragraph { marks: vec![Mark { range, kind }], ..Paragraph::new(text) }
}

fn drawing(kind: DrawingKind, anchor: Anchor) -> Inline {
    Inline::Drawing(Box::new(Drawing {
        id: rt_core::NodeId::new(),
        kind,
        size: Size::new(Length::cm(3.0), Length::cm(2.0)),
        anchor,
        rotation: 0.0,
        flip_horizontal: false,
        flip_vertical: false,
        border: Some(Border { style: BorderStyle::Single, width: Length::pt(1.0), color: Some(Color::BLACK), padding: Length::ZERO }),
        name: "Forme".into(),
        description: String::new(),
    }))
}

fn floating() -> Anchor {
    Anchor::Floating {
        horizontal: (HorizontalFrom::Page, HorizontalAlign::Offset(Length::cm(12.0))),
        vertical: (VerticalFrom::Paragraph, VerticalAlign::Top),
        wrap: Wrap::Tight,
        distance: Default::default(),
        behind_text: false,
        z: 2,
    }
}

fn document() -> Document {
    let mut doc = Document::new();
    let media = MediaId("Pictures/a b.png".into());
    doc.media.insert(media.clone(), Arc::new(Media { mime: "image/png".into(), bytes: include_bytes!("data/red.png").to_vec() }));
    let lists = Arc::make_mut(&mut doc.lists);
    lists.insert(ListId(1), ListDef::bullets());
    lists.insert(ListId(2), ListDef::numbers());
    doc.notes.insert(NoteId(1), Arc::new(Note { kind: NoteKind::Footnote, custom: None, blocks: vec![paragraph(Paragraph::new("note"))] }));
    let comment = |text, parent| {
        Arc::new(Comment {
            author: "Zoé".into(),
            initials: "Z".into(),
            date: String::new(),
            blocks: vec![paragraph(Paragraph::new(text))],
            parent,
            resolved: false,
        })
    };
    doc.comments.insert(CommentId(0), comment("question", None));
    doc.comments.insert(CommentId(1), comment("réponse", Some(CommentId(0))));
    doc.meta.title = "Depuis le modèle <&>".into();
    doc.meta.keywords = vec!["un".into(), "deux".into()];
    doc.meta.custom.insert("Projet".into(), "R&D".into());

    let item = |text, list, restart| Paragraph { list: Some(ListRef { list: ListId(list), level: 0, restart }), ..Paragraph::new(text) };
    let shapes = [
        DrawingKind::Image { media, crop: Crop::default(), opacity: 0.5 },
        DrawingKind::Shape(Shape {
            kind: ShapeKind::Path("M 0 0 L 1 0 C 1 1 0.5 1 0 1 Z".into()),
            fill: Some(Color::rgb(1, 2, 3)),
            blocks: Vec::new(),
        }),
        DrawingKind::TextFrame { blocks: vec![paragraph(Paragraph::new("cadre"))], padding: Default::default(), fill: None },
    ];
    let group: Vec<_> = shapes
        .iter()
        .cloned()
        .map(|kind| {
            let Inline::Drawing(d) = drawing(kind, Anchor::Inline) else { unreachable!() };
            (rt_core::Point::new(Length::cm(1.0), Length::ZERO), *d)
        })
        .collect();
    let mut table = Table::new(2, 2, Length::cm(10.0));
    table.style = Some(StyleId("absent".into()));
    table.rows[0].cells[0].merge = CellMerge::Start;
    table.rows[1].cells[0].merge = CellMerge::Continue;

    let mut body = vec![
        paragraph(Paragraph::styled("Titre", "Heading1")),
        paragraph(item("puce", 1, None)),
        paragraph(item("un", 2, None)),
        paragraph(item("de nouveau un", 2, Some(1))),
        paragraph(with_inline("appel", Inline::Note(NoteId(1)))),
        paragraph(marked("commenté", 0..4, MarkKind::Comment(CommentId(0)))),
        paragraph(marked("lien", 0..4, MarkKind::Link { url: "https://exemple.fr/a b#c".into(), title: "t".into() })),
        paragraph(marked("signet", 0..6, MarkKind::Bookmark { name: "ici".into() })),
        paragraph(with_inline("page ", Inline::Field(Field { kind: FieldKind::PageCount, result: "3".into() }))),
        paragraph(with_inline("odt ", Inline::Unknown { format: "odf".into(), xml: "<text:x/>".into(), fallback: "repli".into() })),
    ];
    body.extend(shapes.iter().cloned().map(|kind| paragraph(with_inline("", drawing(kind, floating())))));
    body.push(paragraph(with_inline("", drawing(DrawingKind::Group(group), Anchor::Inline))));
    body.push(Arc::new(Block::Table(table)));
    doc.sections[0].blocks = body;
    doc.sections[0].page.header.default = Some(vec![paragraph(Paragraph::new("haut"))]);
    doc.sections[0].page.background = Some(Color::rgb(250, 250, 240));
    doc.sections.push(Section { start: SectionStart::Continuous, ..Section::default() });
    doc
}

#[test]
fn a_built_document_keeps_its_content() {
    let written = rt_docx::write(&document()).unwrap();
    std::fs::write(std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("from-model.docx"), &written).unwrap();
    let read = rt_docx::read(&written).unwrap();
    assert_eq!(read.meta.title, "Depuis le modèle <&>");
    assert_eq!((read.meta.keywords.len(), read.meta.custom["Projet"].as_str()), (2, "R&D"));
    assert_eq!(find(&read, "de nouveau").list.and_then(|l| l.restart), Some(1));
    assert_eq!(find(&read, "odt ").plain_text(), "odt repli");
    assert_eq!(read.comments.values().map(|c| c.parent).collect::<Vec<_>>(), [None, Some(CommentId(0))]);
    assert_eq!(read.sections.len(), 2);
    assert_eq!(read.sections[1].start, SectionStart::Continuous);
    let drawings =
        blocks(&read).iter().filter_map(|b| b.as_paragraph()).flat_map(|p| &p.inlines).filter(|i| matches!(i, Inline::Drawing(_))).count();
    assert_eq!(drawings, 4);
    let link = &find(&read, "lien").marks[0].kind;
    assert!(matches!(link, MarkKind::Link { url, .. } if url == "https://exemple.fr/a%20b#c"));
    // What was written once reads and writes the same from then on.
    round_trip(&written);
}

#[test]
fn a_new_and_a_text_document_round_trip() {
    for doc in [Document::new(), Document::from_text("un\n\n\tdeux  trois\u{2028}quatre")] {
        let written = rt_docx::write(&doc).unwrap();
        assert_eq!(rt_docx::read(&written).unwrap().plain_text(), doc.plain_text());
        round_trip(&written);
    }
}
