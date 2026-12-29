//! Behaviour OpenDocument files need: placeholders on paper, double borders, frames that grow.

use rt_core::{Color, Length, NodeId, Size};
use rt_document::*;
use rt_fonts::FontStore;
use rt_layout::Engine;
use rt_scene::{Item, Page};
use std::sync::Arc;

fn lay(paragraph: Paragraph, printing: bool) -> Page {
    let mut doc = Document::new();
    doc.sections[0].blocks = vec![Arc::new(Block::Paragraph(paragraph))];
    let mut engine = Engine::new(FontStore::bundled());
    engine.options.printing = printing;
    engine.layout(&doc).pages.first().map_or_else(|| Page::new(Size::default()), |p| (**p).clone())
}

fn texts(page: &Page) -> Vec<(String, Length)> {
    page.items.iter().filter_map(|i| if let Item::Glyphs(run) = i { Some((run.text.to_string(), run.origin.x)) } else { None }).collect()
}

#[test]
fn a_placeholder_keeps_its_room_on_paper_without_being_seen() {
    let field = Field { kind: FieldKind::Custom { code: "<text:placeholder/>".into() }, result: "<name>".into() };
    let paragraph = Paragraph { inlines: vec![Inline::Field(field)], ..Paragraph::new("\u{FFFC}after") };
    let (screen, paper) = (texts(&lay(paragraph.clone(), false)), texts(&lay(paragraph, true)));
    assert!(screen.iter().any(|t| t.0.contains("<name>")));
    assert!(!paper.iter().any(|t| t.0.contains('<')), "{paper:?}");
    let after = |runs: &[(String, Length)]| runs.iter().find(|t| t.0.contains("after")).map(|t| t.1);
    assert!(after(&paper).is_some_and(|x| x > Length::cm(3.0)), "{paper:?}");
}

#[test]
fn a_double_border_is_two_lines() {
    let side = Some(Border { style: BorderStyle::Double, width: Length::pt(3.0), color: Some(Color::BLACK), padding: Length::ZERO });
    let mut paragraph = Paragraph::new("framed");
    paragraph.props.borders = Some(Borders { top: side, ..Borders::default() });
    let page = lay(paragraph, false);
    let lines: Vec<(Length, Length)> = page
        .items
        .iter()
        .filter_map(|i| if let Item::Line { from, stroke, .. } = i { Some((from.y, stroke.width)) } else { None })
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!((lines[0].1, (lines[1].0 - lines[0].0).abs()), (Length::pt(1.0), Length::pt(2.0)));
}

#[test]
fn a_text_frame_grows_with_its_text() {
    let blocks = (0..5).map(|_| Arc::new(Block::Paragraph(Paragraph::new("line")))).collect();
    let drawing = Drawing {
        id: NodeId::new(),
        kind: DrawingKind::TextFrame { blocks, padding: Default::default(), fill: Some(Color::WHITE) },
        size: Size::new(Length::cm(4.0), Length::cm(0.5)),
        anchor: Anchor::Floating {
            horizontal: (HorizontalFrom::Column, HorizontalAlign::Left),
            vertical: (VerticalFrom::Paragraph, VerticalAlign::Top),
            wrap: Wrap::None,
            distance: Default::default(),
            behind_text: false,
            z: 0,
        },
        rotation: 0.0,
        flip_horizontal: false,
        flip_vertical: false,
        border: None,
        name: String::new(),
        description: String::new(),
    };
    let paragraph = Paragraph { inlines: vec![Inline::Drawing(Box::new(drawing))], ..Paragraph::new("\u{FFFC}") };
    let page = lay(paragraph, false);
    assert_eq!(texts(&page).iter().filter(|t| t.0.contains("line")).count(), 5, "no line is cut off");
}
