#![allow(dead_code, clippy::panic)]

use rt_document::{Block, Document, Position, Range, Step, Table};
use rt_editor::{Command, Editor, check};

pub fn editor(text: &str) -> Editor {
    Editor::new(Document::from_text(text))
}

pub fn run(e: &mut Editor, command: Command) -> bool {
    let changed = e.run(command);
    assert_eq!(check(&e.document), Ok(()));
    changed
}

pub fn text(e: &Editor) -> String {
    e.document.plain_text()
}

pub fn caret(e: &mut Editor, block: usize, offset: usize) {
    e.select(Range::caret(Position::body(block, offset)));
}

pub fn select(e: &mut Editor, from: (usize, usize), to: (usize, usize)) {
    e.select(Range { anchor: Position::body(from.0, from.1), head: Position::body(to.0, to.1) });
}

pub fn cell(table: usize, row: usize, cell: usize, offset: usize) -> Position {
    Position { path: vec![Step::Block(table), Step::Cell { row, cell }, Step::Block(0)], ..Position::body(0, offset) }
}

pub fn table(e: &Editor, block: usize) -> &Table {
    match e.document.sections[0].blocks.get(block).map(|b| &**b) {
        Some(Block::Table(t)) => t,
        other => panic!("no table at {block}: {other:?}"),
    }
}

pub fn paragraph(e: &Editor, block: usize) -> &rt_document::Paragraph {
    let (s, i) = e.document.locate(block).expect("block");
    e.document.sections[s].blocks[i].as_paragraph().expect("paragraph")
}

/// Text of each cell, row by row.
pub fn grid(e: &Editor, block: usize) -> Vec<Vec<String>> {
    table(e, block)
        .rows
        .iter()
        .map(|r| {
            r.cells
                .iter()
                .map(|c| c.blocks.iter().filter_map(|b| b.as_paragraph()).map(|p| p.plain_text()).collect::<Vec<_>>().join("/"))
                .collect()
        })
        .collect()
}

/// Undoes every step and checks the invariants on the way.
pub fn undo_all(e: &mut Editor) {
    while e.undo() {
        assert_eq!(check(&e.document), Ok(()));
    }
}
