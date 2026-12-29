//! How blocks, notes and columns go from page to page.

#![allow(clippy::unwrap_used, clippy::panic)] // A test fails by panicking.

mod build;

use build::*;
use rt_core::Length;
use rt_document::*;
use rt_scene::{Item, Page};
use std::sync::Arc;

/// The same document as Microsoft Word would have written it.
fn word(mut doc: Document) -> Document {
    doc.meta.custom.insert(rt_layout::COLLAPSE_SPACING.into(), "true".into());
    doc
}

fn with_note(kind: NoteKind) -> Document {
    let mut first = text(&format!("body{OBJECT}"));
    first.inlines.push(Inline::Note(NoteId(7)));
    let mut doc = document([first, text("last")]);
    let note = Note { kind, custom: None, blocks: vec![block(text("the note"))] };
    doc.notes.insert(NoteId(7), Arc::new(note));
    doc
}

/// Length of each horizontal line of a page.
fn rules(page: &Page) -> Vec<Length> {
    page.items.iter().filter_map(|i| if let Item::Line { from, to, .. } = i { Some(to.x - from.x) } else { None }).collect()
}

fn baseline(page: &Page, start: &str) -> Length {
    runs(page).iter().find(|r| r.text.starts_with(start)).unwrap().origin.y
}

#[test]
fn endnotes_take_a_page_of_their_own_in_opendocument() {
    let layout = lay(&with_note(NoteKind::Endnote));
    assert_eq!(all_text(&layout), [vec!["i", "body", "last"], vec!["ithe note"]]);
    assert!(rules(&layout.pages[1]).is_empty());
}

#[test]
fn endnotes_follow_the_text_of_word_under_a_line() {
    let layout = lay(&word(with_note(NoteKind::Endnote)));
    assert_eq!(all_text(&layout), [vec!["i", "body", "last", "ithe note"]]);
    assert_eq!(rules(&layout.pages[0]), [Length::inches(2.0)]);
}

#[test]
fn the_line_above_footnotes_depends_on_the_origin() {
    let doc = with_note(NoteKind::Footnote);
    let width = doc.sections[0].page.text_width();
    assert_eq!(rules(&lay(&doc).pages[0]), [width / 4]);
    assert_eq!(rules(&lay(&word(doc)).pages[0]), [Length::inches(2.0)]);
}

#[test]
fn spaces_between_paragraphs_add_up_except_in_word() {
    let gap = |doc: &Document| {
        let page = lay(doc).pages[0].clone();
        baseline(&page, "two") - baseline(&page, "one")
    };
    let spaced = |before: f64, after: f64| {
        let (mut a, mut b) = (text("one"), text("two"));
        a.props.space_after = Some(pt(after));
        b.props.space_before = Some(pt(before));
        document([a, b])
    };
    let none = gap(&spaced(0.0, 0.0));
    assert_eq!(gap(&spaced(30.0, 20.0)) - none, pt(50.0));
    assert_eq!(gap(&word(spaced(30.0, 20.0))) - none, pt(30.0));
}

#[test]
fn word_drops_the_space_above_after_a_manual_break() {
    let mut second = text("two");
    second.props.space_before = Some(pt(30.0));
    second.props.page_break_before = Some(true);
    let doc = document([text("one"), second]);
    let top = |doc: &Document| baseline(&lay(doc).pages[1], "two");
    assert_eq!(top(&doc) - top(&word(doc.clone())), pt(30.0));
}

/// Number of lines in each column of a page, from left to right.
fn columns(page: &Page) -> Vec<usize> {
    let mut out: Vec<(Length, usize)> = Vec::new();
    for run in runs(page).iter().filter(|r| r.text.starts_with("line")) {
        match out.iter_mut().find(|c| c.0 == run.origin.x) {
            Some(c) => c.1 += 1,
            None => out.push((run.origin.x, 1)),
        }
    }
    out.sort();
    out.into_iter().map(|c| c.1).collect()
}

#[test]
fn only_the_last_page_of_long_columns_is_balanced() {
    let mut doc = document((0..90).map(|i| text(&format!("line {i}"))));
    doc.sections[0].page.columns.count = 2;
    doc.sections.push(Section { start: SectionStart::Continuous, blocks: vec![block(text("after"))], ..Section::default() });
    let layout = lay(&doc);
    assert_eq!(layout.pages.len(), 2);
    let (first, last) = (columns(&layout.pages[0]), columns(&layout.pages[1]));
    assert_eq!(first[0], first[1]);
    assert!(last[0].abs_diff(last[1]) <= 1 && last[0] < first[0], "{last:?}");
    assert_eq!(first.iter().chain(&last).sum::<usize>(), 90);
    assert!(baseline(&layout.pages[1], "after") > baseline(&layout.pages[1], "line 89"));
}

#[test]
fn a_break_ending_a_word_paragraph_leaves_no_empty_line() {
    let mut first = text(&format!("one{OBJECT}"));
    first.inlines.push(Inline::PageBreak);
    let mut second = text("two");
    second.props.page_break_before = Some(true);
    let doc = word(document([first.clone(), text("two")]));
    let layout = lay(&doc);
    assert_eq!(layout.pages.len(), 2);
    assert_eq!(baseline(&layout.pages[1], "two"), baseline(&layout.pages[0], "one"));
    assert_eq!(lay(&word(document([first, second]))).pages.len(), 2);
}

#[test]
fn the_text_of_a_note_follows_its_number_directly() {
    let page = lay(&with_note(NoteKind::Footnote)).pages[0].clone();
    let runs = runs(&page);
    let note = runs.iter().find(|r| r.text.ends_with("note")).unwrap();
    assert_eq!(&*note.text, "1the note");
}

#[test]
fn a_kept_heading_leaves_room_for_the_footnote_under_it() {
    // Filled so that the heading and one line fit at the foot of the page, but not with the note of that line.
    let page_of = |fill: usize| {
        let mut heading = text("heading");
        heading.props.keep_with_next = Some(true);
        let mut under = text(&format!("under{OBJECT}"));
        under.inlines.push(Inline::Note(NoteId(1)));
        let mut doc = document((0..fill).map(|i| text(&format!("line {i}"))).chain([heading, under]));
        let note = Note { kind: NoteKind::Footnote, custom: None, blocks: vec![block(text(&words(60)))] };
        doc.notes.insert(NoteId(1), Arc::new(note));
        let layout = lay(&doc);
        let at = |start: &str| layout.pages.iter().position(|p| runs(p).iter().any(|r| r.text.starts_with(start))).unwrap();
        (at("heading"), at("under"))
    };
    for fill in 20..34 {
        let (heading, under) = page_of(fill);
        assert_eq!(heading, under, "after {fill} lines");
    }
}

#[test]
fn the_extra_of_proportional_spacing_may_hang_below_the_page() {
    let spaced = |i: usize| {
        let mut p = text(&format!("line {i}"));
        p.props.line_spacing = Some(LineSpacing::Proportional(3.0));
        p.props.space_after = Some(Length::ZERO);
        p
    };
    let doc = document((0..40).map(spaced));
    let page = lay(&doc).pages[0].clone();
    let shown = lines(&page).len();
    let pitch = baseline(&page, "line 1") - baseline(&page, "line 0");
    let room = doc.sections[0].page.size.height - doc.sections[0].page.margins.top - doc.sections[0].page.margins.bottom;
    assert!(pitch * shown as i64 > room, "the last line's spacing hangs below: {shown}");
}

#[test]
fn room_around_tables_and_under_headers_moves_the_text_down() {
    let mut doc = document([text("before")]);
    let table = Table::new(1, 1, pt(200.0));
    let id = table.id;
    doc.sections[0].blocks.push(Arc::new(Block::Table(table)));
    doc.sections[0].blocks.push(block(text("after")));
    doc.sections[0].page.header.default = Some(vec![block(text(&words(200)))]);
    let place = |doc: &Document| {
        let page = lay(doc).pages[0].clone();
        (baseline(&page, "before"), baseline(&page, "after") - baseline(&page, "before"))
    };
    let plain = place(&doc);
    let section = doc.sections[0].id;
    doc.meta.custom.insert(format!("rt:table-space:{}", id.0), format!("{} {}", pt(5.0).0, pt(10.0).0));
    doc.meta.custom.insert(format!("rt:header-gap:{}", section.0), format!("{} 0", pt(20.0).0));
    let spaced = place(&doc);
    assert_eq!((spaced.0 - plain.0, spaced.1 - plain.1), (pt(20.0), pt(15.0)));
}

#[test]
fn a_first_page_keeps_the_margins_of_its_own_layout() {
    let mut second = text("two");
    second.props.page_break_before = Some(true);
    let mut doc = document([text("one"), second]);
    doc.sections[0].page.first_page_differs = true;
    let plain = lay(&doc);
    let (margin, distance) = (doc.sections[0].page.margins.top, doc.sections[0].page.header_distance);
    let value = format!("{} {} {} {} 0 0 0 0", (margin + pt(90.0)).0, margin.0, distance.0, distance.0);
    doc.meta.custom.insert(format!("rt:first-page:{}", doc.sections[0].id.0), value);
    let moved = lay(&doc);
    assert_eq!(baseline(&moved.pages[0], "one") - baseline(&plain.pages[0], "one"), pt(90.0));
    assert_eq!(baseline(&moved.pages[1], "two"), baseline(&plain.pages[1], "two"));
}

#[test]
fn a_picture_floating_in_a_header_is_drawn() {
    let drawing = Drawing {
        id: rt_core::NodeId::new(),
        kind: DrawingKind::Image { media: MediaId("a.png".into()), crop: Crop::default(), opacity: 1.0 },
        size: rt_core::Size::new(pt(40.0), pt(40.0)),
        anchor: Anchor::Floating {
            horizontal: (HorizontalFrom::Page, HorizontalAlign::Offset(pt(10.0))),
            vertical: (VerticalFrom::Page, VerticalAlign::Offset(pt(20.0))),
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
    let mut head = text(&OBJECT.to_string());
    head.inlines.push(Inline::Drawing(Box::new(drawing)));
    let mut doc = document([text("body")]);
    doc.sections[0].page.header.default = Some(vec![block(head)]);
    let page = lay(&doc).pages[0].clone();
    let at = page.items.iter().find_map(|i| if let Item::Image { area, .. } = i { Some(area.origin) } else { None });
    assert_eq!(at.map(|p| (p.x, p.y)), Some((pt(10.0), pt(20.0))));
}

#[test]
fn opendocument_keeps_the_space_above_after_a_column_break() {
    let mut first = text(&format!("one{OBJECT}"));
    first.inlines.push(Inline::ColumnBreak);
    let mut second = text("two");
    second.props.space_before = Some(pt(30.0));
    let mut doc = document([first, second]);
    doc.sections[0].page.columns.count = 2;
    let page = lay(&doc).pages[0].clone();
    assert_eq!(baseline(&page, "two") - baseline(&page, "one"), pt(30.0));
}

#[test]
fn a_column_break_at_the_start_of_a_paragraph_keeps_its_space_above() {
    let mut second = text(&format!("{OBJECT}two"));
    second.inlines.push(Inline::ColumnBreak);
    second.props.space_before = Some(pt(30.0));
    let mut first = text("one");
    first.props.space_before = Some(pt(30.0));
    let mut doc = document([first, second]);
    doc.sections[0].page.columns.count = 2;
    let page = lay(&doc).pages[0].clone();
    assert_eq!(baseline(&page, "two"), baseline(&page, "one"));
}
