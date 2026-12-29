//! The same documents laid out by RustyText and by LibreOffice.

mod common;

use common::{CARLITO, SERIF, check, pt};
use rt_core::Length;
use rt_document::*;
use std::sync::Arc;

/// LibreOffice writes glyph advances about 0.1 % narrower than the font: half a point at the end of a long line.
const TOLERANCE: f64 = 0.7;

pub const WORDS: &str = "the quick brown fox jumps over the lazy dog while seven wizards vex a jolly daft gnome and \
    Typography rewards patience: AVAVA Te To LT fi fl ffi office affluent efficient 1234567890, wait; really? Yes! ";

fn text(words: usize, shift: usize) -> String {
    WORDS.split_whitespace().cycle().skip(shift).take(words).collect::<Vec<_>>().join(" ")
}

fn styled(font: &str, size: f64, t: &str) -> Paragraph {
    let mut p = Paragraph::new(t);
    let char = CharProps { font: Some(font.into()), size: Some(pt(size)), ..CharProps::default() };
    p.runs.iter_mut().for_each(|r| r.props = char.clone());
    p.mark = char;
    p
}

fn document(paragraphs: Vec<Paragraph>) -> Document {
    let mut doc = Document::new();
    doc.sections[0].blocks = paragraphs.into_iter().map(|p| Arc::new(Block::Paragraph(p))).collect();
    doc
}

#[test]
fn wrapped_paragraphs_in_carlito() {
    let doc = document((0..6).map(|i| styled("Carlito", 11.0, &text(70 + i * 9, i * 5))).collect());
    check(&doc, "carlito", CARLITO, TOLERANCE);
}

#[test]
fn justified_indented_and_spaced_serif() {
    let paragraphs = (0..6)
        .map(|i| {
            let mut p = styled("Liberation Serif", 12.0, &text(60 + i * 11, i * 3));
            p.props.alignment = Some([Alignment::Justify, Alignment::Center, Alignment::End][i % 3]);
            p.props.indent_start = Some(pt(18.0 * (i % 3) as f64));
            p.props.indent_first = Some(pt([24.0, -12.0, 0.0][i % 3]));
            p.props.indent_end = Some(pt(10.0));
            p.props.space_before = Some(pt(6.0));
            p.props.line_spacing = Some(match i % 4 {
                0 => LineSpacing::Proportional(1.5),
                1 => LineSpacing::Exact(pt(16.0)),
                2 => LineSpacing::Proportional(0.9),
                _ => LineSpacing::AtLeast(pt(18.0)),
            });
            p
        })
        .collect();
    check(&document(paragraphs), "serif", SERIF, TOLERANCE);
}

#[test]
fn many_pages_with_widows_and_orphans() {
    let paragraphs = (0..90)
        .map(|i| {
            let mut p = styled("Carlito", 11.0, &text(20 + (i * 37) % 90, i));
            p.props.keep_with_next = Some(i % 11 == 3);
            p.props.keep_together = Some(i % 13 == 5);
            p.props.page_break_before = Some(i == 40);
            p
        })
        .collect();
    check(&document(paragraphs), "pages", CARLITO, TOLERANCE);
}

#[test]
fn mixed_sizes_and_positions_on_a_line() {
    let mut p = styled("Liberation Serif", 12.0, "small BIG raised lowered Small Caps and back to normal text ");
    let base = p.runs[0].clone();
    let run = |len, f: &dyn Fn(&mut CharProps)| {
        let mut r = Run { len, ..base.clone() };
        f(&mut r.props);
        r
    };
    p.runs = vec![
        run(6, &|_| {}),
        run(4, &|c| c.size = Some(pt(24.0))),
        run(6, &|c| c.position = Some(VerticalPosition::Superscript)),
        run(1, &|_| {}),
        run(7, &|c| c.position = Some(VerticalPosition::Subscript)),
        run(1, &|_| {}),
        run(10, &|c| c.small_caps = Some(true)),
        run(p.text.len() - 35, &|c| c.bold = Some(true)),
    ];
    let after = styled("Liberation Serif", 12.0, "after");
    check(&document(vec![p, after]), "positions", SERIF, TOLERANCE);
}

fn tab(at: f64, align: TabAlign, leader: TabLeader) -> TabStop {
    TabStop { position: pt(at), align, leader }
}

#[test]
fn tabs_with_every_alignment() {
    let paragraphs = (0..6)
        .map(|i| {
            let mut p = styled("Carlito", 11.0, "Item\tcentre\tright\t12.50\tend");
            p.props.indent_start = Some(pt(12.0 * (i % 3) as f64));
            p.props.indent_first = Some(pt([0.0, 18.0, -10.0][i % 3]));
            if i < 3 {
                p.props.tabs = Some(vec![
                    tab(120.0, TabAlign::Center, TabLeader::None),
                    tab(220.0, TabAlign::End, TabLeader::None),
                    tab(300.0, TabAlign::Decimal, TabLeader::None),
                    tab(400.0, TabAlign::End, TabLeader::None),
                ]);
            }
            p
        })
        .collect();
    check(&document(paragraphs), "tabs", CARLITO, TOLERANCE);
}

#[test]
fn bulleted_and_numbered_lists() {
    let mut paragraphs = Vec::new();
    for (i, level) in [0, 0, 1, 1, 2, 0, 1, 0].into_iter().enumerate() {
        let mut p = styled("Carlito", 11.0, &text(12 + i * 7, i));
        p.list = Some(ListRef { list: ListId(1), level, restart: None });
        paragraphs.push(p);
    }
    for i in 0..4 {
        let mut p = styled("Carlito", 11.0, &text(15, i));
        p.list = Some(ListRef { list: ListId(2), level: 0, restart: None });
        paragraphs.push(p);
    }
    let mut doc = document(paragraphs);
    doc.lists = Arc::new([(ListId(1), ListDef::numbers()), (ListId(2), ListDef::bullets())].into());
    check(&doc, "lists", CARLITO, TOLERANCE);
}

fn cell(t: &str) -> Cell {
    Cell { blocks: vec![Arc::new(Block::Paragraph(styled("Carlito", 11.0, t)))], ..Cell::default() }
}

fn border() -> Border {
    Border { style: BorderStyle::Single, width: pt(0.5), color: None, padding: Length::ZERO }
}

fn grid_table(rows: usize, header: usize) -> Table {
    let mut table = Table::new(rows, 3, pt(450.0));
    let b = Some(border());
    table.props.borders = Borders { top: b, bottom: b, start: b, end: b, inside_horizontal: b, inside_vertical: b };
    for (r, row) in table.rows.iter_mut().enumerate() {
        row.header = r < header;
        row.cells = (0..3).map(|c| cell(&text(3 + (r * 5 + c * 11) % 23, r + c))).collect();
    }
    table
}

#[test]
fn a_table_over_several_pages_with_a_repeated_header() {
    let mut table = grid_table(70, 1);
    table.rows.iter_mut().for_each(|r| r.cant_split = true);
    let mut doc = document(vec![styled("Carlito", 11.0, "before"), styled("Carlito", 11.0, "after")]);
    doc.sections[0].blocks.insert(1, Arc::new(Block::Table(table)));
    check(&doc, "table", CARLITO, 1.0);
}

/// Where a row is cut between two pages may differ by a line: only the number of pages is held.
#[test]
fn rows_cut_between_pages() {
    let mut doc = document(vec![styled("Carlito", 11.0, "before"), styled("Carlito", 11.0, "after")]);
    doc.sections[0].blocks.insert(1, Arc::new(Block::Table(grid_table(70, 1))));
    let (_, layout) = common::layout(&doc);
    if let Some(theirs) = common::theirs(&doc, "cut_rows", CARLITO) {
        let d = common::compare(&common::ours(&layout), &theirs);
        println!("cut rows: {d:?}");
        assert_eq!(d.pages.0, d.pages.1);
    }
}

#[test]
fn merged_and_aligned_cells() {
    let mut table = grid_table(4, 0);
    table.rows[0].cells = vec![Cell { span: 2, ..cell("spans two columns of the grid") }, cell("last")];
    table.rows[1].cells[0].merge = CellMerge::Start;
    table.rows[2].cells[0] = Cell { merge: CellMerge::Continue, ..Cell::default() };
    table.rows[1].cells[2].vertical = CellVertical::Bottom;
    table.rows[1].cells[2].blocks = cell("low").blocks;
    table.rows[1].cells[1].blocks = cell(&text(40, 2)).blocks;
    table.rows[3].height = Some(pt(60.0));
    table.rows[3].cells[1].vertical = CellVertical::Center;
    let mut doc = document(vec![styled("Carlito", 11.0, "after")]);
    doc.sections[0].blocks.insert(0, Arc::new(Block::Table(table)));
    check(&doc, "merged", CARLITO, 1.0);
}

fn with_note(mut p: Paragraph, id: u32) -> Paragraph {
    p.text.push(OBJECT);
    p.inlines.push(Inline::Note(NoteId(id)));
    p.normalize();
    p
}

#[test]
fn footnotes_take_room_at_the_foot() {
    let mut paragraphs: Vec<Paragraph> = (0..40).map(|i| styled("Carlito", 11.0, &text(30 + i % 7, i))).collect();
    let mut doc = Document::new();
    for (id, at) in [(1, 2), (2, 9), (3, 10), (4, 25)] {
        paragraphs[at] = with_note(paragraphs[at].clone(), id);
        let note = styled("Carlito", 10.0, &text(12 + id as usize * 6, id as usize));
        let note = Note { kind: NoteKind::Footnote, custom: None, blocks: vec![Arc::new(Block::Paragraph(note))] };
        doc.notes.insert(NoteId(id), Arc::new(note));
    }
    doc.sections[0].blocks = paragraphs.into_iter().map(|p| Arc::new(Block::Paragraph(p))).collect();
    let (_, layout) = common::layout(&doc);
    if let Some(theirs) = common::theirs(&doc, "footnotes", CARLITO) {
        // The look of the notes themselves is LibreOffice's choice: only the body is compared.
        let body = |pages: common::Pages| -> Vec<usize> { pages.iter().map(Vec::len).collect() };
        let (ours, theirs) = (body(common::ours(&layout)), body(theirs));
        println!("footnotes: words per page ours {ours:?}, LibreOffice {theirs:?}");
        assert_eq!(ours.len(), theirs.len());
    }
}

#[test]
fn headers_footers_and_page_numbers() {
    let mut doc = document((0..60).map(|i| styled("Carlito", 11.0, &text(30 + i % 9, i))).collect());
    let mut number = styled("Carlito", 11.0, "Page \u{FFFC} of \u{FFFC}");
    number.inlines = vec![
        Inline::Field(Field { kind: FieldKind::PageNumber { format: None, offset: 0 }, result: "1".into() }),
        Inline::Field(Field { kind: FieldKind::PageCount, result: "1".into() }),
    ];
    let mut header = styled("Carlito", 11.0, &text(20, 3));
    header.props.space_after = Some(Length::ZERO);
    number.props.space_after = Some(Length::ZERO);
    // One footer line of 14.5 pt ends where both programs put it.
    doc.sections[0].page.footer_distance = doc.sections[0].page.margins.bottom - pt(14.5);
    doc.sections[0].page.header.default = Some(vec![Arc::new(Block::Paragraph(header))]);
    doc.sections[0].page.footer.default = Some(vec![Arc::new(Block::Paragraph(number))]);
    check(&doc, "header", CARLITO, TOLERANCE);
}

#[test]
fn a_two_column_section_and_a_landscape_page() {
    let paragraphs = |n: usize, shift: usize| -> Vec<Arc<Block>> {
        (0..n).map(|i| Arc::new(Block::Paragraph(styled("Carlito", 11.0, &text(30 + i % 9, i + shift))))).collect()
    };
    let mut doc = Document::new();
    doc.sections[0].blocks = paragraphs(40, 0);
    doc.sections[0].page.columns.count = 2;
    let mut wide = Section { blocks: paragraphs(12, 5), ..Section::default() };
    let size = wide.page.size;
    wide.page.size = rt_core::Size::new(size.height, size.width);
    doc.sections.push(wide);
    check(&doc, "columns", CARLITO, 1.0);
}

#[test]
fn a_drop_cap_and_borders() {
    let mut first = styled("Liberation Serif", 12.0, &text(80, 0));
    first.props.drop_cap = Some(DropCap { lines: 3, chars: 1, distance: pt(3.0) });
    let mut boxed = styled("Liberation Serif", 12.0, &text(30, 9));
    let b = Some(Border { padding: pt(4.0), width: pt(1.0), ..border() });
    boxed.props.borders = Some(Borders { top: b, bottom: b, start: b, end: b, ..Borders::default() });
    let doc = document(vec![first, boxed.clone(), boxed, styled("Liberation Serif", 12.0, &text(30, 4))]);
    check(&doc, "dropcap", SERIF, 2.0);
}
