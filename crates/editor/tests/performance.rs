//! Cost of a keystroke in a document of about 500 pages. Run with `--release -- --nocapture`.

use rt_core::{Length, NodeId, Size};
use rt_document::{Anchor, Block, Document, Drawing, DrawingKind, Inline, Position, Range, Step, Story, Table};
use rt_editor::{Command, Editor, check};
use std::sync::Arc;
use std::time::{Duration, Instant};

const KEYS: usize = 10_000;

/// 6 000 paragraphs of about 330 characters and 100 tables: some 500 pages of A4.
fn large_document() -> Document {
    let line = "Le vif renard brun saute par-dessus le chien paresseux, puis repart vers la forêt. ".repeat(4);
    let mut doc = Document::from_text(&vec![line; 6_000].join("\n"));
    for i in (0..100).rev() {
        let table = Block::Table(Table::new(4, 3, Length::cm(16.0)));
        doc.sections[0].blocks.insert(i * 60 + 1, Arc::new(table));
    }
    doc
}

fn report(name: &str, mut times: Vec<Duration>) -> Duration {
    times.sort();
    let mean = times.iter().sum::<Duration>() / times.len() as u32;
    let at = |share: usize| times[(times.len() - 1) * share / 100];
    println!("{name}: mean {mean:?}, median {:?}, 99% {:?}, worst {:?}", at(50), at(99), at(100));
    mean
}

fn type_keys(e: &mut Editor, mut place: impl FnMut(usize) -> Option<Position>) -> Vec<Duration> {
    let keys = ["a", "b", "c", "d", " "];
    (0..KEYS)
        .map(|i| {
            if let Some(at) = place(i) {
                e.select(Range::caret(at));
            }
            let command = Command::Insert(keys[i % keys.len()].into());
            let start = Instant::now();
            assert!(e.run(command));
            start.elapsed()
        })
        .collect()
}

#[test]
#[cfg_attr(debug_assertions, ignore = "timing needs --release")]
fn a_keystroke_takes_less_than_50_microseconds() {
    let start = large_document();
    let mut e = Editor::new(start.clone());
    e.set_undo_limit(usize::MAX);
    e.select(Range::caret(Position::body(3_000, 0)));
    let continuous = report("continuous typing", type_keys(&mut e, |_| None));
    // Every key somewhere else: each one is an undo step of its own.
    let scattered = report("scattered typing", type_keys(&mut e, |i| Some(Position::body((i * 7_919) % 6_100, 3))));
    let in_cell = |i: usize| {
        (i == 0).then(|| Position { path: vec![Step::Block(61), Step::Cell { row: 2, cell: 1 }, Step::Block(0)], ..Position::body(0, 0) })
    };
    let cell = report("typing in a cell", type_keys(&mut e, in_cell));
    let frame = Drawing {
        id: NodeId::new(),
        kind: DrawingKind::TextFrame { blocks: Document::new().sections[0].blocks.clone(), padding: Default::default(), fill: None },
        size: Size::new(Length::cm(3.0), Length::cm(2.0)),
        anchor: Anchor::Inline,
        rotation: 0.0,
        flip_horizontal: false,
        flip_vertical: false,
        border: None,
        name: String::new(),
        description: String::new(),
    };
    e.select(Range::caret(Position::body(5_000, 0)));
    e.run(Command::InsertDrawing(Box::new(frame)));
    let id = e.document.sections[0].blocks[5_000].as_paragraph().and_then(|p| match p.inlines.first() {
        Some(Inline::Drawing(d)) => Some(d.id),
        _ => None,
    });
    let story = Story::Frame(id.expect("frame"));
    let framed = report("typing in a frame", type_keys(&mut e, |i| (i == 0).then(|| Position { story, ..Position::body(0, 0) })));
    let undo = Instant::now();
    let mut steps = 0;
    while e.undo() {
        steps += 1;
    }
    println!("undo: {steps} steps in {:?}", undo.elapsed());
    assert_eq!(check(&e.document), Ok(()));
    assert!(e.document == start);
    for mean in [continuous, scattered, cell, framed] {
        assert!(mean < Duration::from_micros(50), "{mean:?}");
    }
}
