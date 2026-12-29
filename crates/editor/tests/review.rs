mod common;

use common::*;
use rt_document::{CharProps, MarkKind, Position, RevisionKind};
use rt_editor::{Command as C, Query};

fn query(pattern: &str) -> Query {
    Query { pattern: pattern.into(), ..Query::default() }
}

fn all(pattern: &str, with: &str) -> C {
    C::ReplaceAll { query: query(pattern), with: with.into() }
}

#[test]
fn search_respects_case_words_and_expressions() {
    let e = editor("Chat chaton chat\ndate 2026-12-29");
    let count = |q: Query| e.find_all(&q).map(|f| f.len());
    assert_eq!(count(query("chat")), Ok(3));
    assert_eq!(count(Query { case_sensitive: true, ..query("chat") }), Ok(2));
    assert_eq!(count(Query { whole_word: true, ..query("chat") }), Ok(2));
    assert_eq!(count(Query { regex: true, ..query(r"\d{4}-\d\d") }), Ok(1));
    assert_eq!(count(query(r"\d")), Ok(0));
    assert!(e.find_all(&Query { regex: true, ..query("(") }).is_err() && e.find_all(&query("")).is_err());
}

#[test]
fn replace_all_keeps_formats_and_is_one_step() {
    let mut e = editor("un mot, un mot\nencore un");
    select(&mut e, (0, 3), (0, 6));
    run(&mut e, C::Format(CharProps { bold: Some(true), ..CharProps::default() }));
    run(&mut e, C::InsertBookmark("m".into()));
    run(&mut e, all("mot", "terme"));
    assert_eq!(text(&e), "un terme, un terme\nencore un");
    let p = paragraph(&e, 0);
    assert_eq!((p.runs[1].len, p.runs[1].props.bold), (5, Some(true)));
    assert_eq!(p.marks[0].range, 3..8);
    e.undo();
    assert_eq!(text(&e), "un mot, un mot\nencore un");
    let swap = Query { regex: true, ..query(r"(un) (mot)") };
    run(&mut e, C::ReplaceAll { query: swap, with: "$2 $1".into() });
    assert_eq!(text(&e), "mot un, mot un\nencore un");
}

#[test]
fn replace_one_then_select_the_next() {
    let mut e = editor("a-a-a");
    caret(&mut e, 0, 0);
    let one = C::Replace { query: query("a"), with: "bb".into() };
    run(&mut e, one.clone());
    assert_eq!((text(&e).as_str(), e.selection.anchor.offset), ("a-a-a", 0));
    run(&mut e, one.clone());
    assert_eq!((text(&e).as_str(), e.selection.anchor.offset), ("bb-a-a", 3));
    assert_eq!(e.find_next(&query("a")), Ok(true));
    assert_eq!(e.selection.anchor.offset, 5);
    assert_eq!(e.find_next(&query("a")), Ok(true));
    assert_eq!(e.selection.anchor.offset, 3);
}

fn revisions(e: &rt_editor::Editor, block: usize) -> Vec<(std::ops::Range<usize>, RevisionKind)> {
    let marks = paragraph(e, block).marks.iter();
    marks
        .filter_map(|m| match &m.kind {
            MarkKind::Revision(r) => Some((m.range.clone(), r.kind.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn tracked_changes_are_recorded_accepted_and_rejected() {
    let mut e = editor("vieux texte");
    e.author = "A".into();
    run(&mut e, C::TrackChanges(true));
    assert!(e.state().track_changes);
    caret(&mut e, 0, 11);
    run(&mut e, C::Insert(" neuf".into()));
    select(&mut e, (0, 0), (0, 6));
    run(&mut e, C::Delete);
    assert_eq!(text(&e), "vieux texte neuf");
    assert_eq!(revisions(&e, 0), [(11..16, RevisionKind::Insertion), (0..6, RevisionKind::Deletion)]);
    // What the author typed goes for good.
    caret(&mut e, 0, 16);
    run(&mut e, C::Backspace);
    assert_eq!(text(&e), "vieux texte neu");
    // Delete steps over deleted text instead of getting stuck.
    caret(&mut e, 0, 6);
    run(&mut e, C::Delete);
    assert_eq!(e.selection.head, Position::body(0, 7));
    let recorded = e.document.clone();
    run(&mut e, C::AcceptChanges { all: true });
    assert_eq!(text(&e), "exte neu");
    e.document = recorded;
    run(&mut e, C::RejectChanges { all: true });
    assert_eq!(text(&e), "vieux texte");
    assert!(revisions(&e, 0).is_empty());
}

#[test]
fn a_tracked_format_can_be_rejected_in_the_selection_only() {
    let mut e = editor("ab cd");
    run(&mut e, C::TrackChanges(true));
    for range in [(0, 2), (3, 5)] {
        select(&mut e, (0, range.0), (0, range.1));
        run(&mut e, C::Format(CharProps { bold: Some(true), ..CharProps::default() }));
    }
    caret(&mut e, 0, 1);
    run(&mut e, C::RejectChanges { all: false });
    let bold: Vec<_> = paragraph(&e, 0).runs.iter().map(|r| (r.len, r.props.bold)).collect();
    assert_eq!(bold, [(3, None), (2, Some(true))]);
}

#[test]
fn replacing_while_tracking_keeps_the_old_text() {
    let mut e = editor("le chat");
    run(&mut e, C::TrackChanges(true));
    run(&mut e, all("chat", "chien"));
    assert_eq!(text(&e), "le chatchien");
    // Deleted text is no longer found.
    assert_eq!(e.find_all(&query("chat")).map(|f| f.len()), Ok(0));
    run(&mut e, C::AcceptChanges { all: true });
    assert_eq!(text(&e), "le chien");
}
