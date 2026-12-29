//! Pages, sections, headers, drawings and document settings.

use super::{comes_back, normalised};
use rt_core::{Color, Insets, Length, Point, Size};
use rt_document::*;
use std::sync::Arc;

fn text(text: &str) -> Arc<Block> {
    Arc::new(Block::Paragraph(Paragraph::new(text)))
}

fn section(start: SectionStart, page: PageSetup, t: &str) -> Section {
    Section { start, page, blocks: vec![text(t)], ..Section::default() }
}

#[test]
fn sections_pages_and_headers() {
    let mut doc = normalised(&Document::new());
    doc.settings.even_odd_headers = true;
    doc.settings.track_changes = true;
    doc.settings.hyphenate = true;
    doc.settings.default_tab = Length::cm(2.0);
    doc.settings.footnotes = NoteSettings { format: NumberFormat::LowerLetter, start: 3, restart: Restart::EachPage };
    doc.meta = Metadata {
        title: "T <1>".into(),
        subject: "S".into(),
        author: "A".into(),
        last_author: "L".into(),
        description: "two\nlines".into(),
        keywords: vec!["k".into()],
        created: "2026-01-01T00:00:00".into(),
        modified: "2026-01-02T00:00:00".into(),
        editing_minutes: 61,
        revision: 4,
        custom: [("key".to_owned(), "value".to_owned())].into(),
    };
    let line = Some(Border { style: BorderStyle::Single, width: Length::pt(1.0), color: Some(Color::BLACK), padding: Length::mm(2.0) });
    let numbering = Some(LineNumbering { every: 5, start: 1, distance: Length::mm(5.0), restart: Restart::EachSection });
    let mut first = PageSetup {
        gutter: Length::cm(0.5),
        first_page_differs: true,
        background: Some(Color::rgb(250, 250, 240)),
        borders: Some(PageBorders { top: line, right: None, bottom: line, left: None, from_text: false }),
        number_format: NumberFormat::UpperRoman,
        number_start: Some(3),
        line_numbering: numbering,
        ..PageSetup::default()
    };
    first.header = HeaderFooter { default: Some(vec![text("header")]), first: Some(vec![text("first")]), even: Some(vec![text("even")]) };
    first.footer = HeaderFooter { default: Some(vec![text("footer")]), first: None, even: None };
    let next = PageSetup { number_start: None, header: HeaderFooter::default(), footer: HeaderFooter::default(), ..first.clone() };
    let two = PageSetup { columns: Columns { count: 2, gap: Length::cm(1.0), widths: Vec::new(), separator: None }, ..next.clone() };
    let uneven = Columns {
        count: 2,
        gap: Length::cm(1.0),
        widths: vec![(Length::cm(4.0), Length::cm(1.0)), (Length::cm(9.0), Length::ZERO)],
        separator: Some(Border { style: BorderStyle::Single, width: Length::pt(0.5), color: Some(Color::BLACK), padding: Length::ZERO }),
    };
    let landscape = PageSetup {
        size: Size::new(Length::mm(297.0), Length::mm(210.0)),
        first_page_differs: false,
        margins: Insets::all(Length::cm(1.0)),
        header: HeaderFooter { default: Some(Vec::new()), first: None, even: Some(Vec::new()) },
        footer: HeaderFooter { default: Some(vec![text("other footer")]), first: None, even: None },
        columns: uneven,
        ..next.clone()
    };
    doc.sections = vec![
        section(SectionStart::NewPage, first, "one"),
        section(SectionStart::Continuous, two, "two columns"),
        section(SectionStart::Continuous, next.clone(), "one again"),
        section(SectionStart::NewColumn, next.clone(), "new column"),
        section(SectionStart::OddPage, landscape, "odd"),
        section(SectionStart::NewPage, PageSetup { line_numbering: numbering, ..PageSetup::default() }, "last"),
    ];
    // Continuous sections share the page they are on.
    // The last page shows nothing where the one before showed something.
    let last = &mut doc.sections[5].page;
    last.header = HeaderFooter { default: None, first: None, even: None };
    last.footer = HeaderFooter { default: Some(Vec::new()), first: None, even: None };
    comes_back(&doc)
}

fn drawing(kind: DrawingKind, anchor: Anchor) -> Drawing {
    Drawing {
        id: rt_core::NodeId::new(),
        kind,
        size: Size::new(Length::cm(3.0), Length::cm(2.0)),
        anchor,
        rotation: 0.0,
        flip_horizontal: false,
        flip_vertical: false,
        border: None,
        name: "d".into(),
        description: "what it shows".into(),
    }
}

fn floating(horizontal: (HorizontalFrom, HorizontalAlign), vertical: (VerticalFrom, VerticalAlign), wrap: Wrap) -> Anchor {
    let distance = Insets { top: Length::mm(1.0), right: Length::mm(2.0), bottom: Length::mm(3.0), left: Length::mm(4.0) };
    Anchor::Floating { horizontal, vertical, wrap, distance, behind_text: wrap == Wrap::None, z: 3 }
}

#[test]
fn drawings_of_every_kind() {
    use HorizontalAlign as H;
    use VerticalAlign as V;
    let mut doc = normalised(&Document::new());
    let media = MediaId("Pictures/a.png".into());
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x60\0\0\0\x30\x08\x02\0\0\0????".to_vec();
    doc.media.insert(media.clone(), Arc::new(Media { mime: "image/png".into(), bytes: png }));
    let line = Some(Border { style: BorderStyle::Single, width: Length::pt(2.0), color: Some(Color::BLACK), padding: Length::ZERO });
    let image = DrawingKind::Image { media, crop: Crop { top: 0.1, right: 0.2, bottom: 0.0, left: 0.25 }, opacity: 0.5 };
    let mut drawings = vec![
        Drawing { border: line, flip_horizontal: true, flip_vertical: true, rotation: 90.0, ..drawing(image.clone(), Anchor::Inline) },
        drawing(
            image,
            floating((HorizontalFrom::Page, H::Offset(Length::cm(2.0))), (VerticalFrom::Margin, V::Offset(Length::cm(1.0))), Wrap::Tight),
        ),
        drawing(
            DrawingKind::TextFrame { blocks: vec![text("framed")], padding: Insets::all(Length::mm(2.0)), fill: Some(Color::WHITE) },
            floating((HorizontalFrom::Margin, H::Outside), (VerticalFrom::Line, V::Bottom), Wrap::TopAndBottom),
        ),
        drawing(
            DrawingKind::Group(vec![
                (
                    Point::default(),
                    drawing(DrawingKind::Shape(Shape { kind: ShapeKind::Ellipse, fill: None, blocks: Vec::new() }), Anchor::Inline),
                ),
                (
                    Point::new(Length::cm(1.0), Length::ZERO),
                    drawing(
                        DrawingKind::Shape(Shape { kind: ShapeKind::Rectangle, fill: Some(Color::BLACK), blocks: Vec::new() }),
                        Anchor::Inline,
                    ),
                ),
            ]),
            floating((HorizontalFrom::Character, H::Center), (VerticalFrom::Page, V::Center), Wrap::None),
        ),
    ];
    if let Some(group) = drawings.last_mut() {
        group.size = Size::new(Length::cm(4.0), Length::cm(2.0));
    }
    for (i, kind) in [
        ShapeKind::Rectangle,
        ShapeKind::RoundedRectangle { radius: 0.25 },
        ShapeKind::Ellipse,
        ShapeKind::Line,
        ShapeKind::Arrow,
        ShapeKind::Triangle,
        ShapeKind::Path("M 0 0 L 1 0.5 C 0.5 0.5 0.2 1 0 1 Z".into()),
    ]
    .into_iter()
    .enumerate()
    {
        let blocks = if i == 0 { vec![text("in a shape")] } else { Vec::new() };
        let shape = DrawingKind::Shape(Shape { kind, fill: Some(Color::rgb(9, 9, 9)), blocks });
        let anchor = floating((HorizontalFrom::Column, H::Left), (VerticalFrom::Paragraph, V::Top), Wrap::Square);
        drawings.push(Drawing { border: line, rotation: if i == 1 { 30.0 } else { 0.0 }, ..drawing(shape, anchor) });
    }
    let mut p = Paragraph::new(&"\u{FFFC}".repeat(drawings.len()));
    p.inlines = drawings.into_iter().map(|d| Inline::Drawing(Box::new(d))).collect();
    doc.sections[0].blocks = vec![Arc::new(Block::Paragraph(p))];
    comes_back(&doc)
}

#[test]
fn breaks_inside_a_paragraph_split_it() {
    let mut doc = normalised(&Document::new());
    let mut p = Paragraph::new("a\u{FFFC}b\u{FFFC}");
    p.inlines = vec![Inline::PageBreak, Inline::ColumnBreak];
    let mut q = Paragraph::new("\u{FFFC}c\u{FFFC}");
    q.inlines = vec![Inline::ColumnBreak, Inline::PageBreak];
    doc.sections[0].blocks = vec![Arc::new(Block::Paragraph(p)), Arc::new(Block::Paragraph(q))];
    let back = normalised(&doc);
    let texts: Vec<String> = back.sections[0].blocks.iter().filter_map(|b| b.as_paragraph()).map(|p| p.text.clone()).collect();
    assert_eq!(texts, ["a\u{FFFC}", "b\u{FFFC}", "\u{FFFC}c\u{FFFC}"]);
    comes_back(&back)
}
