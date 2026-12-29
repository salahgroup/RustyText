mod common;

use common::*;
use rt_core::{Color, Length};
use rt_document::{Block, Borders, CellMerge, Range, Shading};
use rt_editor::Command as C;

fn filled(rows: usize, columns: usize) -> rt_editor::Editor {
    let mut e = editor("");
    run(&mut e, C::InsertTable { rows, columns });
    for r in 0..rows {
        for c in 0..columns {
            e.select(Range::caret(cell(0, r, c, 0)));
            run(&mut e, C::Insert(format!("{r}{c}")));
        }
    }
    e
}

fn over(e: &mut rt_editor::Editor, from: (usize, usize), to: (usize, usize)) {
    e.select(Range { anchor: cell(0, from.0, from.1, 0), head: cell(0, to.0, to.1, 0) });
}

#[test]
fn tab_walks_the_cells_and_adds_a_row_at_the_end() {
    let mut e = filled(2, 2);
    e.select(Range::caret(cell(0, 0, 0, 0)));
    for expected in [(0, 1), (1, 0), (1, 1), (2, 0)] {
        run(&mut e, C::Tab);
        assert_eq!(e.selection.head, cell(0, expected.0, expected.1, 0));
    }
    assert_eq!(table(&e, 0).rows.len(), 3);
    run(&mut e, C::BackTab);
    assert_eq!(e.selection.head, cell(0, 1, 1, 0));
    assert!(e.state().in_table);
}

#[test]
fn rows_and_columns() {
    let mut e = filled(2, 2);
    let width: Length = table(&e, 0).grid.iter().copied().sum();
    e.select(Range::caret(cell(0, 0, 0, 0)));
    run(&mut e, C::InsertRow { below: true });
    run(&mut e, C::InsertColumn { after: false });
    assert_eq!(grid(&e, 0), [vec!["", "00", "01"], vec!["", "", ""], vec!["", "10", "11"]]);
    let grown: Length = table(&e, 0).grid.iter().copied().sum();
    assert!((width.0 - grown.0).abs() < 10);
    over(&mut e, (0, 0), (1, 0));
    run(&mut e, C::DeleteColumns);
    assert_eq!(grid(&e, 0), [vec!["00", "01"], vec!["", ""], vec!["10", "11"]]);
    e.select(Range::caret(cell(0, 1, 0, 0)));
    run(&mut e, C::DeleteRows);
    assert_eq!(grid(&e, 0), [["00", "01"], ["10", "11"]]);
    over(&mut e, (0, 0), (1, 0));
    run(&mut e, C::DeleteRows);
    assert!(matches!(&*e.document.sections[0].blocks[0], Block::Paragraph(_)));
    e.undo();
    assert_eq!(grid(&e, 0), [["00", "01"], ["10", "11"]]);
}

#[test]
fn merging_and_splitting_cells() {
    let mut e = filled(3, 3);
    over(&mut e, (0, 0), (1, 1));
    assert_eq!(e.state().cells, Some((2, 2)));
    run(&mut e, C::MergeCells);
    let t = table(&e, 0);
    assert_eq!((t.rows[0].cells[0].span, t.rows[0].cells[0].merge, t.rows[1].cells[0].merge), (2, CellMerge::Start, CellMerge::Continue));
    assert_eq!(grid(&e, 0)[0], ["00/01/10/11", "02"]);
    // The row holding the start of a merge goes: the merge moves down with its text.
    e.select(Range::caret(cell(0, 0, 1, 0)));
    run(&mut e, C::DeleteRows);
    assert_eq!(grid(&e, 0)[0], ["00/01/10/11", "12"]);
    e.undo();
    // A column through the merge.
    e.select(Range::caret(cell(0, 2, 0, 0)));
    run(&mut e, C::InsertColumn { after: true });
    assert_eq!(table(&e, 0).rows[1].cells[0].span, 3);
    e.undo();
    e.select(Range::caret(cell(0, 0, 0, 0)));
    run(&mut e, C::SplitCell { rows: 1, columns: 1 });
    assert!(table(&e, 0).rows.iter().flat_map(|r| &r.cells).all(|c| c.merge == CellMerge::None));
    run(&mut e, C::SplitCell { rows: 1, columns: 3 });
    assert_eq!(table(&e, 0).grid.len(), 4);
    assert_eq!(table(&e, 0).rows[0].cells.len(), 4);
    e.select(Range::caret(cell(0, 2, 2, 0)));
    run(&mut e, C::SplitCell { rows: 2, columns: 1 });
    let t = table(&e, 0);
    assert_eq!((t.rows.len(), t.rows[2].cells[0].merge, t.rows[2].cells[2].merge), (4, CellMerge::Start, CellMerge::None));
}

#[test]
fn sorting_compares_numbers_by_value() {
    let mut e = editor("");
    run(&mut e, C::InsertTable { rows: 4, columns: 1 });
    for (r, value) in ["Prix", "10", "9,5", "abc"].iter().enumerate() {
        e.select(Range::caret(cell(0, r, 0, 0)));
        run(&mut e, C::Insert((*value).into()));
    }
    run(&mut e, C::SortTable { column: 0, descending: false, header: true });
    assert_eq!(grid(&e, 0).concat(), ["Prix", "9,5", "10", "abc"]);
    run(&mut e, C::SortTable { column: 0, descending: true, header: true });
    assert_eq!(grid(&e, 0).concat(), ["Prix", "abc", "10", "9,5"]);
}

#[test]
fn widths_borders_and_backgrounds() {
    let mut e = filled(2, 2);
    e.select(Range::caret(cell(0, 0, 0, 0)));
    run(&mut e, C::ColumnWidth { column: 1, width: Length::cm(3.0) });
    assert_eq!(table(&e, 0).grid[1], Length::cm(3.0));
    let shading = Shading { fill: Some(Color::rgb(1, 2, 3)), ..Shading::default() };
    over(&mut e, (0, 0), (0, 1));
    run(&mut e, C::CellShading(Some(shading)));
    run(&mut e, C::CellBorders(Borders::default()));
    let t = table(&e, 0);
    assert_eq!((t.rows[0].cells[1].shading, t.rows[1].cells[0].shading), (Some(shading), None));
}

#[test]
fn a_selection_of_cells_is_copied_cleared_and_pasted() {
    let mut e = filled(3, 3);
    over(&mut e, (0, 0), (1, 1));
    let copied = e.copy().expect("cells");
    assert_eq!(copied.plain_text(), "00\n01\n10\n11\n");
    run(&mut e, C::Delete);
    assert_eq!(grid(&e, 0), [["", "", "02"], ["", "", "12"], ["20", "21", "22"]]);
    e.select(Range::caret(cell(0, 2, 2, 2)));
    run(&mut e, C::Paste(Box::new(copied)));
    let c = &table(&e, 0).rows[2].cells[2];
    assert!(c.blocks.iter().any(|b| b.as_table().is_some()));
}

#[test]
fn a_selection_from_text_into_a_table_takes_the_whole_table() {
    let mut e = editor("avant\naprès");
    caret(&mut e, 0, 5);
    run(&mut e, C::InsertTable { rows: 1, columns: 1 });
    e.select(Range { anchor: rt_document::Position::body(0, 2), head: cell(1, 0, 0, 0) });
    run(&mut e, C::Delete);
    // The empty paragraph that followed the table stays.
    assert_eq!(text(&e), "av\n\naprès");
}

#[test]
fn backspace_around_a_table() {
    let mut e = editor("");
    run(&mut e, C::InsertTable { rows: 1, columns: 1 });
    run(&mut e, C::Insert("x".into()));
    caret(&mut e, 1, 0);
    run(&mut e, C::Backspace);
    assert_eq!(e.selection.head, cell(0, 0, 0, 1));
    e.select(Range::caret(cell(0, 0, 0, 0)));
    assert!(!run(&mut e, C::Backspace));
    run(&mut e, C::DeleteTable);
    assert_eq!(e.document.sections[0].blocks.len(), 1);
}
