#![allow(clippy::panic)]
//! A long random session: every command must keep the model sound, and undoing everything must give it back.

use rt_core::{Color, Length, NodeId, Size};
use rt_document::{
    Alignment, Anchor, Block, Border, BorderStyle, Borders, CharProps, CommentId, Document, Drawing, DrawingKind, Field, FieldKind,
    HeaderVariant, Media, NoteKind, ParaProps, Position, Range, SectionStart, Shading, Step, Story, Style, StyleKind,
};
use rt_editor::{Case, Command as C, Editor, ListKind, Motion, Query, check};
use std::sync::Arc;

struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        // xorshift64*: enough to mix commands, and the same on every run.
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        ((self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize) % n.max(1)
    }
    fn flag(&mut self) -> bool {
        self.below(2) == 1
    }
    fn pick<T: Clone>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())].clone()
    }
}

/// Every paragraph position of the body, headers, notes, comments and frames.
fn places(doc: &Document) -> Vec<(Story, Vec<Step>, usize)> {
    fn walk(story: Story, blocks: &[Arc<Block>], prefix: &[Step], base: usize, out: &mut Vec<(Story, Vec<Step>, usize)>) {
        for (i, block) in blocks.iter().enumerate() {
            let mut path = prefix.to_vec();
            path.push(Step::Block(base + i));
            match &**block {
                Block::Paragraph(p) => {
                    out.push((story, path, p.text.len()));
                    for inline in &p.inlines {
                        if let rt_document::Inline::Drawing(d) = inline
                            && let DrawingKind::TextFrame { blocks, .. } = &d.kind
                        {
                            walk(Story::Frame(d.id), blocks, &[], 0, out);
                        }
                    }
                }
                Block::Table(t) => {
                    for (row, r) in t.rows.iter().enumerate() {
                        for (cell, c) in r.cells.iter().enumerate() {
                            let mut inner = path.clone();
                            inner.push(Step::Cell { row, cell });
                            walk(story, &c.blocks, &inner, 0, out);
                        }
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    let mut base = 0;
    for (section, s) in doc.sections.iter().enumerate() {
        walk(Story::Body, &s.blocks, &[], base, &mut out);
        base += s.blocks.len();
        if let Some(h) = &s.page.header.default {
            walk(Story::Header { section, variant: HeaderVariant::Default }, h, &[], 0, &mut out);
        }
    }
    doc.notes.iter().for_each(|(id, n)| walk(Story::Note(*id), &n.blocks, &[], 0, &mut out));
    doc.comments.iter().for_each(|(id, c)| walk(Story::Comment(*id), &c.blocks, &[], 0, &mut out));
    out
}

fn position(random: &mut Random, places: &[(Story, Vec<Step>, usize)]) -> Position {
    let (story, mut path, len) = random.pick(places);
    let offset = random.below(len + 2);
    // Now and then a position that no longer means anything.
    if random.below(20) == 0 {
        path.push(Step::Cell { row: random.below(5), cell: random.below(5) });
    }
    Position { story, path, offset }
}

fn select(random: &mut Random, e: &mut Editor) {
    let places = places(&e.document);
    let body = places.iter().filter(|p| p.0 == Story::Body).count();
    // Mostly the body, so that it gets the most work.
    let pool = if random.below(4) > 0 { &places[..body] } else { &places[..] };
    let anchor = position(random, pool);
    let head = match random.below(10) {
        0..=4 => anchor.clone(),
        5..=6 => Position { offset: random.below(40), ..anchor.clone() },
        _ => position(random, pool),
    };
    e.select(Range { anchor, head });
}

fn lines() -> Borders {
    let line = Border { style: BorderStyle::Single, width: Length::pt(1.0), color: None, padding: Length::ZERO };
    Borders { top: Some(line), ..Borders::default() }
}

fn frame() -> Drawing {
    Drawing {
        id: NodeId::new(),
        kind: DrawingKind::TextFrame {
            blocks: Document::from_text("in a frame").sections[0].blocks.clone(),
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
    }
}

fn command(random: &mut Random, e: &Editor, clipboard: &Option<Document>) -> C {
    let words = ["a", "b", " ", "é", "👩‍👩‍👧", "e\u{301}", "mot ", "un\ndeux", ".", "12"];
    let comment = CommentId(e.document.comments.keys().nth(random.below(3)).map_or(1, |c| c.0));
    let drawing = places(&e.document).iter().find_map(|p| match p.0 {
        Story::Frame(id) => Some(id),
        _ => None,
    });
    let query = Query { pattern: random.pick(&["a", "mot", "e", "d.u"]).into(), regex: random.flag(), ..Query::default() };
    let with = random.pick(&["", "z", "long replacement", "é"]).to_owned();
    let bold = CharProps { bold: Some(random.flag()), ..CharProps::default() };
    let variant = random.pick(&[HeaderVariant::Default, HeaderVariant::First, HeaderVariant::Even]);
    match random.below(100) {
        0..=17 => C::Insert(random.pick(&words).into()),
        18 => C::Split,
        19 => C::Backspace,
        20 => C::Delete,
        21 => C::DeleteWordBack,
        22 => C::DeleteWordForward,
        23 => random.pick(&[C::LineBreak, C::PageBreak, C::ColumnBreak]),
        24 => C::SectionBreak(random.pick(&[SectionStart::NewPage, SectionStart::Continuous])),
        25 => C::Tab,
        26 => C::BackTab,
        27..=29 => clipboard.clone().map_or(C::Split, |d| C::Paste(Box::new(d))),
        30 => C::MoveSelection { to: position(random, &places(&e.document)), copy: random.flag() },
        31..=32 => C::Format(bold),
        33 => C::Paragraph(ParaProps { alignment: Some(random.pick(&[Alignment::Start, Alignment::End])), ..ParaProps::default() }),
        34 => C::Style(random.pick(&["Normal", "Heading1", "Heading2", "Strong", "Mine"]).into()),
        35 => C::DefineStyle { id: "Mine".into(), style: Box::new(Style { char: bold, ..Style::new("Mine", StyleKind::Paragraph) }) },
        36 => C::UpdateStyle(random.pick(&["Normal", "Mine", "Emphasis"]).into()),
        37 => C::ClearFormatting,
        38 => e.format_clip().map_or(C::Split, |c| C::ApplyFormat(Box::new(c))),
        39 => C::ChangeCase(random.pick(&[Case::Upper, Case::Lower, Case::Title, Case::Sentence, Case::Toggle])),
        40..=41 => C::ToggleList(random.pick(&[ListKind::Bullets, ListKind::Numbers])),
        42 => C::ListLevel(random.pick(&[-1, 1, 20])),
        43 => C::RestartList(random.pick(&[None, Some(3)])),
        44 => C::ContinueList,
        45..=46 => C::InsertTable { rows: 1 + random.below(3), columns: 1 + random.below(3) },
        47 => C::InsertRow { below: random.flag() },
        48 => C::InsertColumn { after: random.flag() },
        49 => C::DeleteRows,
        50 => C::DeleteColumns,
        51 => C::DeleteTable,
        52..=53 => C::MergeCells,
        54..=55 => C::SplitCell { rows: 1 + random.below(3) as u16, columns: 1 + random.below(3) as u16 },
        56 => C::SortTable { column: random.below(3), descending: random.flag(), header: random.flag() },
        57 => C::ColumnWidth { column: random.below(4), width: Length::cm(random.below(8) as f64) },
        58 => C::CellBorders(if random.flag() { lines() } else { Borders::default() }),
        59 => C::CellShading(Some(Shading { fill: Some(Color::WHITE), ..Shading::default() })),
        60 => C::InsertImage {
            media: Box::new(Media { mime: "image/png".into(), bytes: vec![random.below(3) as u8 + 1] }),
            width: Length::cm(1.0),
            height: Length::cm(1.0),
        },
        61 => C::InsertDrawing(Box::new(frame())),
        62 => drawing.map_or(C::Split, C::DeleteDrawing),
        63..=64 => C::InsertNote(random.pick(&[NoteKind::Footnote, NoteKind::Endnote])),
        65..=66 => C::InsertComment("note".into()),
        67 => C::ReplyComment { to: comment, text: "yes".into() },
        68 => C::ResolveComment { id: comment, resolved: random.flag() },
        69 => C::DeleteComment(comment),
        70 => C::InsertLink { url: "https://example.org".into(), title: String::new(), text: random.pick(&["", "here"]).into() },
        71 => C::RemoveLink,
        72 => C::InsertBookmark(random.pick(&["one", "two"]).into()),
        73 => C::DeleteBookmark(random.pick(&["one", "two", "_Toc1"]).into()),
        74 => C::InsertField(Field { kind: FieldKind::PageCount, result: "2".into() }),
        75..=76 => C::EditHeader { section: random.below(3), footer: false, variant },
        77 => C::RemoveHeader { section: random.below(3), footer: false, variant },
        78 => C::InsertToc { levels: 1 + random.below(3) as u8 },
        79 => C::UpdateToc,
        80..=81 => C::Replace { query, with },
        82 => C::ReplaceAll { query, with },
        83..=84 => C::TrackChanges(random.below(3) == 0),
        85..=86 => C::AcceptChanges { all: random.below(4) == 0 },
        87..=88 => C::RejectChanges { all: random.below(4) == 0 },
        _ => C::Insert(random.pick(&words).into()),
    }
}

/// Size of the document, to keep the session from growing without end.
fn weight(doc: &Document) -> usize {
    places(doc).iter().map(|p| 20 + p.2).sum()
}

fn session(seed: u64, steps: usize) {
    let mut random = Random(seed);
    let start = Document::from_text("Titre\nUn premier paragraphe.\nUn second, avec des mots.\nFin");
    let mut e = Editor::new(start.clone());
    e.set_undo_limit(usize::MAX);
    e.author = "Tester".into();
    let mut clipboard = None;
    let mut commands = 0;
    let mut recent: Vec<String> = Vec::new();
    while commands < steps {
        if weight(&e.document) > 6_000 {
            e.selection = Range::caret(Position::body(0, 0));
            e.select_all();
            e.run(C::Delete);
        }
        if random.below(3) > 0 {
            select(&mut random, &mut e);
        }
        match random.below(40) {
            0 => {
                e.undo();
            }
            1 => {
                e.redo();
            }
            2 => clipboard = e.copy().or(clipboard),
            3 => clipboard = e.cut().or(clipboard),
            4 => e.move_to(random.pick(&[Motion::PreviousWord, Motion::NextCharacter, Motion::End]), random.flag()),
            5 => e.select_all(),
            _ => {
                let command = command(&mut random, &e, &clipboard);
                recent.push(format!("{command:?} at {:?}", e.selection).chars().take(600).collect());
                e.run(command);
                commands += 1;
            }
        }
        if let Err(broken) = check(&e.document) {
            let last = recent.len().saturating_sub(5);
            panic!("seed {seed}, command {commands}: {broken}\n{}", recent[last..].join("\n"));
        }
        if commands % 500 == 0 {
            e.state();
        }
        if recent.len() > 100 {
            recent.drain(..50);
        }
    }
    while e.undo() {
        assert_eq!(check(&e.document), Ok(()), "seed {seed} while undoing");
    }
    assert!(e.document == start, "seed {seed}: undoing everything did not give the start back:\n{:#?}", e.document);
}

#[test]
fn a_hundred_thousand_random_commands() {
    for seed in 1..=100_u64 {
        session(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15), 1_000);
    }
}
