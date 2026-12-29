#![allow(clippy::panic)]
//! Faults found by the random session, each reduced to its cause.

mod common;

use common::*;
use rt_core::{Length, NodeId, Size};
use rt_document::{Anchor, Document, Drawing, DrawingKind, Inline, NoteKind, Position, Range, SectionStart, Story};
use rt_editor::{Command as C, Editor};

fn add_frame(e: &mut Editor) -> Story {
    let id = NodeId::new();
    let drawing = Drawing {
        id,
        kind: DrawingKind::TextFrame {
            blocks: Document::from_text("cadre").sections[0].blocks.clone(),
            padding: Default::default(),
            fill: None,
        },
        size: Size::new(Length::cm(3.0), Length::cm(2.0)),
        anchor: Anchor::Inline,
        rotation: 0.0,
        flip_horizontal: false,
        flip_vertical: false,
        border: None,
        name: String::new(),
        description: String::new(),
    };
    run(e, C::InsertDrawing(Box::new(drawing)));
    let at = e.selection.head.clone();
    let p = e.document.paragraph(&at).expect("host");
    let Some(Inline::Drawing(d)) = p.inlines.last() else { panic!("no frame") };
    Story::Frame(d.id)
}

fn into(e: &mut Editor, story: Story) {
    e.select(Range::caret(Position { story, ..Position::body(0, 0) }));
}

/// A body whose only paragraph anchors a frame that holds a footnote.
fn note_in_a_frame() -> Editor {
    let mut e = editor("");
    let frame = add_frame(&mut e);
    into(&mut e, frame);
    run(&mut e, C::InsertNote(NoteKind::Footnote));
    assert_eq!(e.document.notes.len(), 1);
    e
}

#[test]
fn a_section_never_ends_on_a_table() {
    let mut e = editor("");
    run(&mut e, C::InsertTable { rows: 1, columns: 1 });
    caret(&mut e, 1, 0);
    run(&mut e, C::SectionBreak(SectionStart::NewPage));
    caret(&mut e, 1, 0);
    // The empty paragraph is the last of its section, though not of the body.
    run(&mut e, C::Backspace);
    assert_eq!(e.document.sections.len(), 2);
}

#[test]
fn no_note_goes_into_a_frame_outside_the_body() {
    let mut e = editor("a");
    caret(&mut e, 0, 1);
    run(&mut e, C::InsertNote(NoteKind::Footnote));
    let frame = add_frame(&mut e);
    into(&mut e, frame);
    assert!(!run(&mut e, C::InsertNote(NoteKind::Footnote)));
}

#[test]
fn pasting_a_frame_brings_its_note() {
    let mut e = note_in_a_frame();
    into(&mut e, Story::Body);
    e.select_all();
    let copied = e.copy().expect("selection");
    e.move_to(rt_editor::Motion::End, false);
    run(&mut e, C::Paste(Box::new(copied)));
    assert_eq!(e.document.notes.len(), 2);
}

#[test]
fn accepting_a_deletion_inside_a_frame_drops_its_note() {
    let mut e = note_in_a_frame();
    into(&mut e, Story::Body);
    let Some(Inline::Drawing(d)) = paragraph(&e, 0).inlines.first() else { panic!("no frame") };
    let frame = Story::Frame(d.id);
    run(&mut e, C::TrackChanges(true));
    into(&mut e, frame);
    e.select_all();
    run(&mut e, C::Delete);
    run(&mut e, C::AcceptChanges { all: true });
    assert!(e.document.notes.is_empty());
}

#[test]
fn a_comment_inside_a_note_survives_a_move() {
    let mut e = editor("ab cd");
    caret(&mut e, 0, 2);
    run(&mut e, C::InsertNote(NoteKind::Footnote));
    run(&mut e, C::Insert("note".into()));
    e.select_all();
    run(&mut e, C::InsertComment("vu".into()));
    select(&mut e, (0, 0), (0, "ab\u{FFFC}".len()));
    let end = paragraph(&e, 0).text.len();
    run(&mut e, C::MoveSelection { to: Position::body(0, end), copy: false });
    assert_eq!((e.document.notes.len(), e.document.comments.len()), (1, 1));
}
