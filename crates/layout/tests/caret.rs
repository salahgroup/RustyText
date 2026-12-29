//! From a point to the text and back.

#![allow(clippy::unwrap_used, clippy::panic)] // A test fails by panicking.

mod build;

use build::*;
use rt_core::{Length, Point, Rect};
use rt_document::*;
use rt_layout::{Layout, Move};
use std::sync::Arc;

fn middle(area: Rect) -> Point {
    Point::new(area.origin.x, area.origin.y + area.size.height / 2)
}

/// Every place between two characters of a paragraph is found again from where its caret is drawn.
fn round_trips(layout: &Layout, position: impl Fn(usize) -> Position, text: &str) {
    for offset in text.char_indices().map(|c| c.0).chain([text.len()]) {
        let at = position(offset);
        let (page, area) = layout.caret(&at).unwrap_or_else(|| panic!("no caret at {offset}"));
        let found = layout.hit(page, middle(area)).unwrap_or_else(|| panic!("no hit at {offset}"));
        let (back_page, back) = layout.caret(&found).unwrap_or_else(|| panic!("no caret back at {offset}"));
        // Two offsets may share one place (where directions meet): the place must be the same.
        assert_eq!((back_page, back), (page, area), "offset {offset} of {text:?} came back as {}", found.offset);
    }
}

#[test]
fn carets_round_trip_on_wrapped_lines() {
    let t = words(60);
    let layout = lay(&document([text(&t)]));
    round_trips(&layout, |o| Position::body(0, o), &t);
    let (_, first) = layout.caret(&Position::body(0, 0)).unwrap();
    let (_, last) = layout.caret(&Position::body(0, t.len())).unwrap();
    assert!(last.origin.y > first.origin.y);
}

#[test]
fn right_to_left_text_runs_from_the_right() {
    let hebrew = "שלום עולם";
    let mut p = text(hebrew);
    p.props.right_to_left = Some(true);
    let doc = document([p]);
    let layout = lay(&doc);
    let x = |o| layout.caret(&Position::body(0, o)).unwrap().1.origin.x;
    assert!(x(0) > x(2) && x(2) > x(hebrew.len()), "the caret moves leftwards");
    let setup = &doc.sections[0].page;
    assert_eq!(x(0).to_pt().round(), (setup.size.width - setup.margins.right).to_pt().round());
    round_trips(&layout, |o| Position::body(0, o), hebrew);
}

#[test]
fn mixed_directions_stay_exact() {
    let t = "abc אבג דהו def";
    let layout = lay(&document([text(t)]));
    let at = |sub: &str| t.find(sub).unwrap();
    let x = |o| layout.caret(&Position::body(0, o)).unwrap().1.origin.x;
    // Inside the Hebrew words the caret goes leftwards, outside rightwards.
    assert!(x(at("a")) < x(at("b")));
    assert!(x(at("א")) > x(at("ב")));
    assert!(x(at("d")) > x(at("ו")) && x(at("d")) < x(at("e")));
    round_trips(&layout, |o| Position::body(0, o), t);
    let range = Range { anchor: Position::body(0, 2), head: Position::body(0, at("ב")) };
    // "c ", then "א" on the far side of the Hebrew: two separate areas.
    assert_eq!(layout.selection(&range).len(), 2);
}

fn table_document() -> Document {
    let mut table = Table::new(2, 2, pt(300.0));
    for (r, row) in table.rows.iter_mut().enumerate() {
        for (c, cell) in row.cells.iter_mut().enumerate() {
            cell.blocks = vec![block(text(&format!("cell {r}{c} {}", words(6))))];
        }
    }
    let mut doc = document([text("before"), text("after")]);
    doc.sections[0].blocks.insert(1, Arc::new(Block::Table(table)));
    doc
}

fn cell(row: usize, cell: usize, offset: usize) -> Position {
    Position { path: vec![Step::Block(1), Step::Cell { row, cell }, Step::Block(0)], ..Position::body(0, offset) }
}

#[test]
fn carets_in_cells_and_moves_between_them() {
    let doc = table_document();
    let layout = lay(&doc);
    let t = doc.paragraph(&cell(1, 1, 0)).unwrap().text.clone();
    round_trips(&layout, |o| cell(1, 1, o), &t);
    // Down from the last line of a cell goes to the cell below, not to the neighbour.
    let mut at = cell(0, 1, 2);
    let mut goal = None;
    for _ in 0..10 {
        let (next, x) = layout.go(&at, Move::LineDown, goal).unwrap();
        (at, goal) = (next, Some(x));
        if at.path != cell(0, 1, 0).path {
            break;
        }
    }
    assert_eq!(at.path, cell(1, 1, 0).path);
    // Up from the first line of the table leaves it.
    let (up, _) = layout.go(&cell(0, 0, 0), Move::LineUp, None).unwrap();
    assert_eq!(up.path, vec![Step::Block(0)]);
}

#[test]
fn line_and_page_moves() {
    let paragraphs: Vec<Paragraph> = (0..80).map(|_| text(&words(30))).collect();
    let layout = lay(&document(paragraphs));
    assert!(layout.pages.len() > 2);
    let start = Position::body(0, 8);
    let (end, _) = layout.go(&start, Move::LineEnd, None).unwrap();
    let (home, _) = layout.go(&end, Move::LineStart, None).unwrap();
    assert_eq!(home, Position::body(0, 0));
    let line_of = |p: &Position| layout.caret(p).unwrap().1.origin.y;
    assert_eq!(line_of(&end), line_of(&home));
    let (down, x) = layout.go(&start, Move::LineDown, None).unwrap();
    assert!(line_of(&down) > line_of(&start));
    assert_eq!(layout.go(&down, Move::LineUp, Some(x)).unwrap().0, start);
    let (next, _) = layout.go(&start, Move::PageDown, None).unwrap();
    assert_eq!(layout.caret(&next).unwrap().0, 1);
}

#[test]
fn a_header_is_its_own_story() {
    let mut doc = document([text("body")]);
    doc.sections[0].page.header.default = Some(vec![block(text("running head"))]);
    let layout = lay(&doc);
    let at = Position { story: Story::Header { section: 0, variant: HeaderVariant::Default }, path: vec![Step::Block(0)], offset: 3 };
    let (page, area) = layout.caret(&at).unwrap();
    assert_eq!(layout.hit(page, middle(area)), Some(at));
}

#[test]
fn a_ligature_holds_several_carets() {
    let mut p = text("office");
    p.runs[0].props.font = Some("Carlito".into());
    let layout = lay(&document([p]));
    let x: Vec<Length> = (0..=6).map(|o| layout.caret(&Position::body(0, o)).unwrap().1.origin.x).collect();
    assert!(x.windows(2).all(|w| w[0] < w[1]), "{x:?}");
}

#[test]
fn positions_outside_the_document_do_not_fail() {
    let layout = lay(&document([text("été")]));
    assert!(layout.caret(&Position::body(9, 0)).is_none());
    assert!(layout.caret(&Position::body(0, 999)).is_some());
    assert!(layout.hit(99, Point::default()).is_some());
    assert!(layout.hit(0, Point::new(pt(-1e6), pt(1e6))).is_some());
    assert!(Layout::default().hit(0, Point::default()).is_none());
    let range = Range { anchor: Position::body(0, 1), head: Position::body(40, 0) };
    assert!(!layout.selection(&range).is_empty());
}
