//! Text, styles, lists, tables, notes, fields and tracked changes.

use super::{comes_back, normalised};
use rt_core::{Color, Language, Length};
use rt_document::*;
use std::sync::Arc;

fn body(doc: &mut Document, blocks: Vec<Block>) {
    doc.sections[0].blocks = blocks.into_iter().map(Arc::new).collect();
}

fn text(text: &str) -> Block {
    Block::Paragraph(Paragraph::new(text))
}

fn formatted(text: &str, props: CharProps) -> Paragraph {
    let mut p = Paragraph::new(text);
    p.runs[0].props = props;
    p
}

/// A document read once from its own file, the starting point of the comparisons.
fn base() -> Document {
    normalised(&Document::new())
}

#[test]
fn a_new_document() {
    let doc = base();
    assert_eq!(doc.styles.styles.len(), Document::new().styles.styles.len(), "every built-in style is kept");
    comes_back(&doc)
}

#[test]
fn every_character_and_paragraph_property() {
    let mut doc = base();
    let border = |style, color| Some(Border { style, width: Length::pt(1.5), color, padding: Length::mm(1.0) });
    let char = CharProps {
        font: Some("Liberation Serif".into()),
        font_asian: Some("Noto Sans CJK".into()),
        font_complex: Some("DejaVu Sans".into()),
        size: Some(Length::pt(13.5)),
        bold: Some(true),
        italic: Some(false),
        underline: Some(Underline { style: UnderlineStyle::Wave, color: Some(Color::rgb(1, 2, 3)), words_only: true }),
        strike: Some(true),
        color: Some(Some(Color::rgb(10, 20, 30))),
        highlight: Some(Some(Color::rgb(255, 255, 0))),
        position: Some(VerticalPosition::Custom { raise: -0.2, scale: 0.6 }),
        small_caps: Some(true),
        all_caps: Some(false),
        hidden: Some(false),
        outline: Some(true),
        shadow: Some(true),
        spacing: Some(Length::pt(0.5)),
        scale: Some(0.9),
        kerning: Some(false),
        language: Some(Language("de-CH".into())),
        double_strike: None,
    };
    let para = ParaProps {
        alignment: Some(Alignment::Distribute),
        indent_start: Some(Length::cm(1.0)),
        indent_end: Some(Length::cm(0.5)),
        indent_first: Some(Length::cm(-0.75)),
        space_before: Some(Length::pt(6.0)),
        space_after: Some(Length::pt(0.0)),
        contextual_spacing: Some(true),
        line_spacing: Some(LineSpacing::AtLeast(Length::pt(15.0))),
        tabs: Some(vec![
            TabStop { position: Length::cm(3.0), align: TabAlign::Decimal, leader: TabLeader::MiddleDots },
            TabStop { position: Length::cm(6.0), align: TabAlign::Bar, leader: TabLeader::None },
        ]),
        keep_with_next: Some(true),
        keep_together: Some(false),
        page_break_before: Some(true),
        orphans: Some(3),
        widows: Some(0),
        hyphenate: Some(true),
        right_to_left: Some(false),
        borders: Some(Borders {
            top: border(BorderStyle::Triple, Some(Color::BLACK)),
            bottom: border(BorderStyle::Double, None),
            inside_horizontal: border(BorderStyle::Single, Some(Color::BLACK)),
            ..Borders::default()
        }),
        shading: Some(Shading { fill: Some(Color::rgb(200, 200, 200)), foreground: Some(Color::BLACK), pattern: 25 }),
        outline_level: None,
        drop_cap: Some(DropCap { lines: 3, chars: 1, distance: Length::mm(2.0) }),
    };
    let mut p = formatted("  leading,  double and trailing  \ttab\u{2028}break\u{00AD}<&\"> ", char.clone());
    p.props = para.clone();
    p.mark = CharProps { italic: Some(true), ..CharProps::default() };
    let empty = Paragraph { mark: char, ..Paragraph::default() };
    let styles = Arc::make_mut(&mut doc.styles);
    let style = Style {
        based_on: Some(StyleId::normal()),
        next: Some(StyleId::heading(1)),
        para: ParaProps {
            tabs: Some(vec![TabStop { position: Length::cm(2.0), align: TabAlign::Center, leader: TabLeader::Dots }]),
            ..para
        },
        hidden: true,
        ..Style::new("Mon style à moi", StyleKind::Paragraph)
    };
    styles.styles.insert("Mine".into(), style);
    let child = Style {
        based_on: Some("Mine".into()),
        para: ParaProps {
            tabs: Some(vec![TabStop { position: Length::cm(2.0), align: TabAlign::Clear, leader: TabLeader::None }]),
            ..ParaProps::default()
        },
        ..Style::new("Child", StyleKind::Paragraph)
    };
    styles.styles.insert("Child".into(), child);
    body(&mut doc, vec![Block::Paragraph(p), Block::Paragraph(empty), Block::Paragraph(Paragraph::styled("styled", "Child"))]);
    comes_back(&doc)
}

#[test]
fn lists_of_every_marker() {
    let mut doc = base();
    let mut numbers = ListDef::numbers();
    numbers.name = Some("My numbers".into());
    numbers.levels[1].marker = Marker::Number { format: NumberFormat::UpperRoman, template: "(%1.%2)".into() };
    numbers.levels[2].marker = Marker::Number { format: NumberFormat::None, template: "-".into() };
    numbers.levels[3].marker = Marker::None;
    numbers.levels[4].start = 7;
    numbers.levels[4].char.bold = Some(true);
    numbers.levels[4].gap = Length::mm(2.0);
    let lists = Arc::make_mut(&mut doc.lists);
    lists.insert(ListId(1), numbers);
    lists.insert(ListId(2), ListDef::bullets());
    let item = |t: &str, list, level, restart| {
        Block::Paragraph(Paragraph { list: Some(ListRef { list: ListId(list), level, restart }), ..Paragraph::new(t) })
    };
    let mut continued = Paragraph::new("second paragraph of an item");
    continued.props.indent_start = doc.lists.get(&ListId(1)).and_then(|l| l.levels[2].para.indent_start);
    body(
        &mut doc,
        vec![
            item("deep first", 1, 2, None),
            Block::Paragraph(continued),
            item("top", 1, 0, Some(4)),
            item("bullet", 2, 0, None),
            item("again", 1, 1, None),
            text("end"),
        ],
    );
    comes_back(&doc)
}

#[test]
fn tables() {
    let mut doc = base();
    let mut table = Table::new(3, 3, Length::cm(12.0));
    table.props.alignment = Some(Alignment::Center);
    table.props.indent = Length::cm(0.5);
    table.props.spacing = Length::mm(1.0);
    table.props.autofit = true;
    table.rows[0].header = true;
    table.rows[0].height = Some(Length::cm(1.0));
    table.rows[1].exact = true;
    table.rows[1].height = Some(Length::cm(2.0));
    table.rows[1].cant_split = true;
    table.rows[0].cells.remove(1);
    table.rows[0].cells[0].span = 2;
    table.rows[1].cells[2].merge = CellMerge::Start;
    table.rows[2].cells[2].merge = CellMerge::Continue;
    let cell = &mut table.rows[1].cells[0];
    cell.shading = Some(Shading { fill: Some(Color::rgb(1, 2, 3)), ..Shading::default() });
    cell.padding = Some(rt_core::Insets::all(Length::mm(1.5)));
    cell.vertical = CellVertical::Bottom;
    cell.borders.top =
        Some(Border { style: BorderStyle::Dotted, width: Length::pt(1.0), color: Some(Color::BLACK), padding: Length::ZERO });
    cell.blocks = vec![Arc::new(Block::Table(Table::new(1, 1, Length::cm(2.0)))), Arc::new(text("after the inner table"))];
    body(&mut doc, vec![Block::Table(table), text("after")]);
    comes_back(&doc)
}

#[test]
fn notes_comments_fields_and_marks() {
    let mut doc = base();
    let blocks = |t: &str| vec![Arc::new(text(t))];
    doc.notes.insert(NoteId(1), Arc::new(Note { kind: NoteKind::Footnote, custom: None, blocks: blocks("foot") }));
    doc.notes.insert(NoteId(2), Arc::new(Note { kind: NoteKind::Endnote, custom: Some("*".into()), blocks: blocks("end") }));
    let comment = |parent, resolved| Comment {
        author: "A & B".into(),
        initials: "AB".into(),
        date: "2026-01-01T10:00:00".into(),
        blocks: blocks("remark"),
        parent,
        resolved,
    };
    doc.comments.insert(CommentId(3), Arc::new(comment(None, true)));
    doc.comments.insert(CommentId(4), Arc::new(comment(Some(CommentId(3)), false)));
    let field = |kind, result: &str| Inline::Field(Field { kind, result: result.into() });
    let inlines = vec![
        Inline::Note(NoteId(1)),
        Inline::Note(NoteId(2)),
        field(FieldKind::PageNumber { format: Some(NumberFormat::LowerRoman), offset: 1 }, "ii"),
        field(FieldKind::PageCount, "9"),
        field(FieldKind::Date { format: "d MMMM yyyy".into(), fixed: false }, "1 May 2026"),
        field(FieldKind::Date { format: "dd/MM/yy".into(), fixed: true }, "01/05/26"),
        field(FieldKind::Time { format: "HH:mm".into(), fixed: false }, "10:00"),
        field(FieldKind::Author, "me"),
        field(FieldKind::Title, "t"),
        field(FieldKind::Subject, "s"),
        field(FieldKind::FileName { with_path: true }, "/a.odt"),
        field(FieldKind::Chapter { level: 2 }, "Intro"),
        field(FieldKind::Reference { bookmark: "here".into(), page: true }, "3"),
        field(FieldKind::Sequence { name: "Figure".into(), format: NumberFormat::Decimal }, "1"),
        field(FieldKind::Custom { code: "MERGEFIELD name".into() }, "Zoë"),
    ];
    let mut p = Paragraph::new(&"\u{FFFC}".repeat(inlines.len()));
    p.inlines = inlines;
    let mut q = Paragraph::new("linked words, commented words, bookmarked words");
    let mark = |range, kind| Mark { range, kind };
    q.marks = vec![
        mark(0..0, MarkKind::Bookmark { name: "point".into() }),
        mark(0..12, MarkKind::Link { url: "#here".into(), title: "go".into() }),
        mark(14..29, MarkKind::Comment(CommentId(3))),
        mark(31..47, MarkKind::Bookmark { name: "here".into() }),
        mark(47..47, MarkKind::Comment(CommentId(4))),
    ];
    q.runs = vec![
        Run { len: 3, style: Some("Strong".into()), props: CharProps::default() },
        Run { len: 30, style: None, props: CharProps { italic: Some(true), ..CharProps::default() } },
        Run { len: 14, style: Some("Emphasis".into()), props: CharProps { bold: Some(true), ..CharProps::default() } },
    ];
    body(&mut doc, vec![Block::Paragraph(p), Block::Paragraph(q)]);
    comes_back(&doc)
}

#[test]
fn tracked_changes() {
    let mut doc = base();
    let revision = |kind| MarkKind::Revision(Revision { kind, author: "R".into(), date: "2026-01-01T00:00:00".into() });
    let marked = |t: &str, range: std::ops::Range<usize>, kind: RevisionKind| {
        let mut p = Paragraph::new(t);
        p.marks = vec![Mark { range, kind: revision(kind) }];
        Block::Paragraph(p)
    };
    let old = CharProps { bold: Some(true), ..CharProps::default() };
    body(
        &mut doc,
        vec![
            marked("one deleted word", 4..12, RevisionKind::Deletion),
            marked("inserted over", 0..13, RevisionKind::Insertion),
            marked("two paragraphs", 0..3, RevisionKind::Insertion),
            marked("reformatted", 0..11, RevisionKind::Format(Box::new(old), None)),
            marked("cut from here", 4..13, RevisionKind::Deletion),
            marked("all of this one", 0..15, RevisionKind::Deletion),
            marked("up to here, kept", 0..12, RevisionKind::Deletion),
            text("end"),
        ],
    );
    comes_back(&doc)
}
