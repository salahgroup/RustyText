mod common;

use common::*;
use rt_core::Length;
use rt_document::{Block, CharProps, Inline, Position, Range, SectionStart, Story};
use rt_editor::{Command as C, Motion};

#[test]
fn typing_and_erasing_by_grapheme_and_word() {
    let mut e = editor("");
    run(&mut e, C::Insert("Un été 👩‍👩‍👧".into()));
    run(&mut e, C::Backspace);
    assert_eq!(text(&e), "Un été ");
    run(&mut e, C::DeleteWordBack);
    assert_eq!(text(&e), "Un ");
    e.move_to(Motion::Start, false);
    run(&mut e, C::DeleteWordForward);
    assert_eq!(text(&e), "");
    assert!(!run(&mut e, C::Backspace) && !run(&mut e, C::Delete));
    undo_all(&mut e);
    assert_eq!(text(&e), "");
}

#[test]
fn a_selection_over_paragraphs_is_replaced() {
    let mut e = editor("premier\nsecond\ntroisième");
    select(&mut e, (0, 3), (2, 4));
    run(&mut e, C::Insert("X".into()));
    assert_eq!(text(&e), "preXsième");
    e.undo();
    assert_eq!(text(&e), "premier\nsecond\ntroisième");
    assert_eq!(e.selection.head, Position::body(2, 4));
    assert!(e.redo());
    assert_eq!(text(&e), "preXsième");
}

#[test]
fn joining_and_splitting_paragraphs() {
    let mut e = editor("ab\ncd");
    caret(&mut e, 1, 0);
    run(&mut e, C::Backspace);
    assert_eq!((text(&e).as_str(), e.selection.head.offset), ("abcd", 2));
    run(&mut e, C::Split);
    assert_eq!(text(&e), "ab\ncd");
    caret(&mut e, 0, 2);
    run(&mut e, C::Delete);
    assert_eq!(text(&e), "abcd");
}

#[test]
fn enter_after_a_heading_gives_the_next_style() {
    let mut e = editor("Titre");
    run(&mut e, C::Style("Heading1".into()));
    caret(&mut e, 0, 5);
    run(&mut e, C::Split);
    assert_eq!((paragraph(&e, 0).style.0.as_str(), paragraph(&e, 1).style.0.as_str()), ("Heading1", "Normal"));
}

#[test]
fn breaks() {
    let mut e = editor("ab");
    caret(&mut e, 0, 1);
    run(&mut e, C::LineBreak);
    run(&mut e, C::PageBreak);
    run(&mut e, C::ColumnBreak);
    assert_eq!(paragraph(&e, 0).inlines, [Inline::PageBreak, Inline::ColumnBreak]);
    run(&mut e, C::SectionBreak(SectionStart::Continuous));
    assert_eq!(e.document.sections.len(), 2);
    assert_eq!(e.selection.head, Position::body(1, 0));
    run(&mut e, C::Backspace);
    assert_eq!(e.document.sections.len(), 1);
    assert_eq!(text(&e), "a\nb");
    undo_all(&mut e);
    assert_eq!((text(&e).as_str(), e.document.sections.len()), ("ab", 1));
}

#[test]
fn deleting_across_sections_merges_them() {
    let mut e = editor("un\ndeux");
    caret(&mut e, 0, 2);
    run(&mut e, C::SectionBreak(SectionStart::NewPage));
    select(&mut e, (0, 1), (2, 2));
    run(&mut e, C::Delete);
    assert_eq!((text(&e).as_str(), e.document.sections.len()), ("uux", 1));
}

#[test]
fn the_chosen_format_applies_to_the_next_characters() {
    let mut e = editor("ab");
    caret(&mut e, 0, 2);
    run(&mut e, C::Format(CharProps { bold: Some(true), ..CharProps::default() }));
    assert_eq!(e.state().char.bold, Some(true));
    run(&mut e, C::Insert("c".into()));
    run(&mut e, C::Insert("d".into()));
    let p = paragraph(&e, 0);
    assert_eq!(p.runs.iter().map(|r| (r.len, r.props.bold)).collect::<Vec<_>>(), [(2, None), (2, Some(true))]);
    // Moving away forgets the choice.
    caret(&mut e, 0, 1);
    run(&mut e, C::Format(CharProps { size: Some(Length::pt(30.0)), ..CharProps::default() }));
    caret(&mut e, 0, 0);
    assert_eq!(e.state().char.size, Some(Length::pt(11.0)));
}

#[test]
fn typing_is_undone_word_by_word() {
    let mut e = editor("");
    for c in "un mot".chars() {
        run(&mut e, C::Insert(c.to_string()));
    }
    e.undo();
    assert_eq!(text(&e), "un ");
    e.undo();
    assert_eq!(text(&e), "");
    e.redo();
    e.redo();
    assert_eq!(text(&e), "un mot");
    // Typing elsewhere is a step of its own.
    caret(&mut e, 0, 0);
    run(&mut e, C::Insert("A".into()));
    run(&mut e, C::Insert("B".into()));
    e.undo();
    assert_eq!(text(&e), "un mot");
}

#[test]
fn untouched_blocks_stay_shared() {
    let mut e = editor("un\ndeux");
    let before = e.document.clone();
    caret(&mut e, 0, 0);
    run(&mut e, C::Insert("x".into()));
    assert!(std::sync::Arc::ptr_eq(&before.sections[0].blocks[1], &e.document.sections[0].blocks[1]));
    e.undo();
    assert!(std::sync::Arc::ptr_eq(&before.sections[0].blocks[0], &e.document.sections[0].blocks[0]));
}

#[test]
fn copy_cut_paste_keep_the_format() {
    let mut e = editor("gras ici\nfin");
    select(&mut e, (0, 0), (0, 4));
    run(&mut e, C::Format(CharProps { bold: Some(true), ..CharProps::default() }));
    select(&mut e, (0, 0), (1, 1));
    let copied = e.copy().expect("selection");
    assert_eq!(copied.plain_text(), "gras ici\nf");
    caret(&mut e, 1, 3);
    run(&mut e, C::Paste(Box::new(copied)));
    assert_eq!(text(&e), "gras ici\nfingras ici\nf");
    assert_eq!(paragraph(&e, 1).runs[1].props.bold, Some(true));
    select(&mut e, (0, 0), (0, 5));
    let cut = e.cut().expect("selection");
    assert_eq!((cut.plain_text().as_str(), text(&e).as_str()), ("gras ", "ici\nfingras ici\nf"));
    caret(&mut e, 0, 3);
    assert!(e.copy().is_none());
}

#[test]
fn drag_and_drop_moves_or_copies() {
    let mut e = editor("abc def");
    select(&mut e, (0, 0), (0, 4));
    run(&mut e, C::MoveSelection { to: Position::body(0, 7), copy: false });
    assert_eq!(text(&e), "defabc ");
    select(&mut e, (0, 0), (0, 3));
    run(&mut e, C::MoveSelection { to: Position::body(0, 7), copy: true });
    assert_eq!(text(&e), "defabc def");
    // Dropping inside the selection does nothing.
    select(&mut e, (0, 0), (0, 5));
    assert!(!run(&mut e, C::MoveSelection { to: Position::body(0, 2), copy: false }));
}

#[test]
fn logical_movement_enters_and_leaves_tables() {
    let mut e = editor("ab\ncd");
    caret(&mut e, 0, 2);
    run(&mut e, C::InsertTable { rows: 2, columns: 2 });
    caret(&mut e, 0, 2);
    let mut seen = vec![e.selection.head.clone()];
    for _ in 0..6 {
        e.move_to(Motion::NextCharacter, false);
        seen.push(e.selection.head.clone());
    }
    assert_eq!(&seen[1..5], [cell(1, 0, 0, 0), cell(1, 0, 1, 0), cell(1, 1, 0, 0), cell(1, 1, 1, 0)]);
    assert_eq!(seen[5], Position::body(2, 0));
    e.move_to(Motion::PreviousCharacter, false);
    e.move_to(Motion::PreviousCharacter, false);
    assert_eq!(e.selection.head, cell(1, 1, 1, 0));
    e.move_to(Motion::PreviousParagraph, false);
    assert_eq!(e.selection.head, cell(1, 1, 0, 0));
    e.move_to(Motion::End, true);
    assert_eq!(e.selection.head, Position::body(3, 2));
    e.move_to(Motion::Start, false);
    e.move_to(Motion::NextWord, false);
    assert_eq!(e.selection.head, Position::body(0, 2));
}

#[test]
fn clicks_and_select_all() {
    let mut e = editor("un deux\nfin");
    e.select_word(&Position::body(0, 4));
    assert_eq!(e.selection.ordered(), (&Position::body(0, 3), &Position::body(0, 7)));
    e.select_paragraph(&Position::body(1, 1));
    assert_eq!(e.selection.ordered(), (&Position::body(1, 0), &Position::body(1, 3)));
    caret(&mut e, 1, 3);
    run(&mut e, C::InsertTable { rows: 1, columns: 2 });
    run(&mut e, C::Insert("dans".into()));
    e.select_all();
    assert_eq!(e.selection.anchor.path.len(), 3);
    e.select_all();
    assert_eq!((e.selection.anchor.clone(), e.selection.head.path.len()), (Position::body(0, 0), 1));
}

#[test]
fn a_stale_position_never_breaks_anything() {
    let mut e = editor("é");
    let wild = Position { story: Story::Note(rt_document::NoteId(9)), path: Vec::new(), offset: 99 };
    e.selection = Range { anchor: Position::body(12, 7), head: wild };
    run(&mut e, C::Insert("a".into()));
    e.selection = Range::caret(Position::body(0, 2));
    run(&mut e, C::Insert("b".into()));
    assert!(matches!(&*e.document.sections[0].blocks[0], Block::Paragraph(_)));
    // Both wild ends came back into the body, so the typing replaced that selection.
    assert_eq!(text(&e), "ab");
    e.selection = Range::caret(cell(40, 3, 3, 3));
    e.state();
    e.move_to(Motion::NextWord, true);
    run(&mut e, C::DeleteRows);
}

#[test]
fn several_lines_become_paragraphs_at_once() {
    let mut e = editor("avantaprès");
    caret(&mut e, 0, 5);
    run(&mut e, C::Insert(" un\r\ndeux\ntrois ".into()));
    assert_eq!(text(&e), "avant un\ndeux\ntrois après");
    assert_eq!(e.selection.head, Position::body(2, 6));
    let many = "x\n".repeat(50_000);
    let start = std::time::Instant::now();
    run(&mut e, C::Insert(many));
    assert!(start.elapsed().as_secs() < 30);
    undo_all(&mut e);
    assert_eq!(text(&e), "avantaprès");
}
