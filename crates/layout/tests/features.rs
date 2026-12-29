//! What the lines and pages show.

#![allow(clippy::unwrap_used, clippy::panic)] // A test fails by panicking.

mod build;

use build::*;
use rt_core::{Color, Length};
use rt_document::*;
use rt_fonts::FontStore;
use rt_layout::{Engine, Options};
use rt_scene::{Item, LinkTarget};
use std::sync::Arc;

fn with_inline(before: &str, inline: Inline, after: &str) -> Paragraph {
    let mut p = text(&format!("{before}{OBJECT}{after}"));
    p.inlines.push(inline);
    p
}

#[test]
fn words_are_cut_where_the_hyphenator_says() {
    let mut p = text("aaaa extraordinairement bbbb");
    p.props.hyphenate = Some(true);
    p.props.indent_end = Some(pt(350.0));
    let doc = document([p]);
    let mut engine = Engine::new(FontStore::bundled());
    let plain = lines(&engine.layout(&doc).pages[0]);
    engine.set_hyphenator(Some(Arc::new(
        |word: &str, _: &rt_core::Language| {
            if word == "extraordinairement" { vec![5, 11] } else { Vec::new() }
        },
    )));
    let cut = lines(&engine.layout(&doc).pages[0]);
    assert_eq!(plain[0], "aaaa");
    assert_eq!(cut[0], "aaaa extraordina-");
    assert!(cut[1].starts_with("irement"));
}

#[test]
fn a_soft_hyphen_shows_only_where_the_line_breaks() {
    let narrow = |t: &str| {
        let mut p = text(t);
        p.props.indent_end = Some(pt(370.0));
        lines(&lay(&document([p])).pages[0])
    };
    assert_eq!(narrow("in\u{ad}put"), ["input"]);
    assert_eq!(narrow("aaaaaaaaaaa in\u{ad}comprehensible"), ["aaaaaaaaaaa in-", "comprehensible"]);
}

#[test]
fn a_word_wider_than_the_line_is_cut() {
    let out = all_text(&lay(&document([text(&"w".repeat(300))])));
    assert!(out[0].len() > 2);
    assert_eq!(out[0].concat().len(), 300);
}

#[test]
fn hidden_and_deleted_text_is_left_out() {
    let mut p = text("kept secret removed");
    let plain = p.runs[0].clone();
    let hidden = CharProps { hidden: Some(true), ..plain.props.clone() };
    p.runs = vec![Run { len: 5, ..plain.clone() }, Run { len: 7, props: hidden, ..plain.clone() }, Run { len: 7, ..plain }];
    let deletion = Revision { kind: RevisionKind::Deletion, author: "a".into(), date: String::new() };
    p.marks.push(Mark { range: 12..19, kind: MarkKind::Revision(deletion) });
    let doc = document([p]);
    assert_eq!(lines(&lay(&doc).pages[0]), ["kept"]);
    let mut engine = Engine::new(FontStore::bundled());
    engine.options = Options { show_revisions: true, ..Options::default() };
    assert_eq!(lines(&engine.layout(&doc).pages[0]), ["kept removed"]);
}

#[test]
fn highlight_underline_links_and_marks_are_drawn() {
    let mut p = text("see the site and more");
    p.runs[0].props.highlight = Some(Some(Color::rgb(255, 255, 0)));
    p.runs[0].props.underline = Some(Underline { style: UnderlineStyle::Double, color: None, words_only: false });
    p.marks.push(Mark { range: 8..12, kind: MarkKind::Link { url: "https://example.org".into(), title: String::new() } });
    p.marks.push(Mark { range: 0..0, kind: MarkKind::Bookmark { name: "top".into() } });
    let mut last = text("back");
    last.marks.push(Mark { range: 0..4, kind: MarkKind::Link { url: "#top".into(), title: String::new() } });
    let doc = document([p, last]);
    let layout = lay(&doc);
    let page = &layout.pages[0];
    let rects = page.items.iter().filter(|i| matches!(i, Item::Rect { .. })).count();
    assert!(rects >= 3, "highlight and two underlines: {rects}");
    assert!(matches!(&page.links[0].target, LinkTarget::Url(u) if u == "https://example.org"));
    assert!(matches!(page.links[1].target, LinkTarget::Page { index: 0, .. }));
    let mut engine = Engine::new(FontStore::bundled());
    engine.options.show_marks = true;
    assert!(lines(&engine.layout(&doc).pages[0])[0].contains('¶'));
}

#[test]
fn fields_show_their_values() {
    let field = |kind| Inline::Field(Field { kind, result: "?".into() });
    let mut heading = text("Chapter one");
    heading.style = StyleId::heading(1);
    let sequence = || with_inline("Figure ", field(FieldKind::Sequence { name: "fig".into(), format: NumberFormat::Decimal }), "");
    let mut far = text("target");
    far.props.page_break_before = Some(true);
    far.marks.push(Mark { range: 0..6, kind: MarkKind::Bookmark { name: "t".into() } });
    let mut doc = document([
        heading,
        with_inline("in ", field(FieldKind::Chapter { level: 1 }), ""),
        with_inline("by ", field(FieldKind::Author), ""),
        with_inline("on ", field(FieldKind::Date { format: "yyyy-MM-dd".into(), fixed: false }), ""),
        with_inline("see page ", field(FieldKind::Reference { bookmark: "t".into(), page: true }), ""),
        with_inline("of ", field(FieldKind::PageCount), ""),
        sequence(),
        sequence(),
        far,
    ]);
    doc.meta.author = "Ada".into();
    let mut engine = Engine::new(FontStore::bundled());
    engine.options.now = (20_816, 0);
    let page = lines(&engine.layout(&doc).pages[0]);
    assert_eq!(page, ["Chapter one", "in Chapter one", "by Ada", "on 2026-12-29", "see page 2", "of 2", "Figure 1", "Figure 2"]);
}

#[test]
fn lists_are_numbered_across_the_document() {
    let item = |level, restart| {
        let mut p = text("x");
        p.list = Some(ListRef { list: ListId(1), level, restart });
        p
    };
    let mut doc = document([item(0, None), item(1, None), item(1, None), text("between"), item(0, None), item(1, None), item(0, Some(9))]);
    doc.lists = Arc::new([(ListId(1), ListDef::numbers())].into());
    assert_eq!(lines(&lay(&doc).pages[0]), ["1.x", "a.x", "b.x", "between", "2.x", "a.x", "9.x"]);
}

#[test]
fn first_and_even_pages_have_their_own_header() {
    let head = |t: &str| Some(vec![block(text(t))]);
    let mut doc = document((0..3).map(|i| {
        let mut p = text(&format!("page {i}"));
        p.props.page_break_before = Some(i > 0);
        p
    }));
    doc.settings.even_odd_headers = true;
    let setup = &mut doc.sections[0].page;
    setup.first_page_differs = true;
    setup.header = HeaderFooter { default: head("odd"), first: head("first"), even: head("even") };
    let heads: Vec<String> = all_text(&lay(&doc)).iter().map(|p| p[0].clone()).collect();
    assert_eq!(heads, ["first", "even", "odd"]);
}

#[test]
fn sections_start_on_the_page_asked() {
    let mut doc = document([text("one")]);
    doc.sections.push(Section { start: SectionStart::OddPage, blocks: vec![block(text("two"))], ..Section::default() });
    let layout = lay(&doc);
    assert_eq!(all_text(&layout), [vec!["one".to_owned()], vec![], vec!["two".to_owned()]]);
}

#[test]
fn columns_of_a_continuous_section_are_balanced() {
    let mut doc = document((0..12).map(|i| text(&format!("line {i}"))));
    doc.sections[0].page.columns.count = 3;
    doc.sections.push(Section { start: SectionStart::Continuous, blocks: vec![block(text("after"))], ..Section::default() });
    let layout = lay(&doc);
    assert_eq!(layout.pages.len(), 1);
    let runs = runs(&layout.pages[0]);
    let mut columns: Vec<(Length, usize)> = Vec::new();
    for run in runs.iter().filter(|r| r.text.starts_with("line")) {
        match columns.iter_mut().find(|c| c.0 == run.origin.x) {
            Some(c) => c.1 += 1,
            None => columns.push((run.origin.x, 1)),
        }
    }
    assert_eq!(columns.iter().map(|c| c.1).collect::<Vec<_>>(), [4, 4, 4]);
    let lowest = runs.iter().filter(|r| r.text.starts_with("line")).map(|r| r.origin.y).max().unwrap();
    assert!(runs.iter().any(|r| &*r.text == "after" && r.origin.y > lowest));
}

#[test]
fn a_long_footnote_goes_on_to_the_next_page() {
    let note = Note { kind: NoteKind::Footnote, custom: None, blocks: vec![block(text(&words(1500)))] };
    let mut doc = document([with_inline("body", Inline::Note(NoteId(1)), "")]);
    doc.notes.insert(NoteId(1), Arc::new(note));
    let layout = lay(&doc);
    assert_eq!(layout.pages.len(), 2);
    let shown: usize = all_text(&layout).concat().iter().map(|l| l.split_whitespace().filter(|w| w.len() > 2).count()).sum();
    // Every word once, and "body1".
    assert_eq!(
        shown,
        1500 - "alpha beta gamma delta epsilon zeta eta theta".split_whitespace().cycle().take(1500).filter(|w| w.len() <= 2).count() + 1
    );
}

fn picture(anchor: Anchor) -> (Inline, Media) {
    let drawing = Drawing {
        id: rt_core::NodeId::new(),
        kind: DrawingKind::Image { media: MediaId("p".into()), crop: Crop::default(), opacity: 1.0 },
        size: rt_core::Size::new(pt(100.0), pt(60.0)),
        anchor,
        rotation: 0.0,
        flip_horizontal: false,
        flip_vertical: false,
        border: None,
        name: String::new(),
        description: String::new(),
    };
    (Inline::Drawing(Box::new(drawing)), Media { mime: "image/png".into(), bytes: Vec::new() })
}

#[test]
fn a_picture_in_the_line_raises_it_and_a_floating_one_pushes_the_text() {
    let (inline, _) = picture(Anchor::Inline);
    let layout = lay(&document([with_inline("a ", inline, " b"), text("next")]));
    let area = layout.pages[0].items.iter().find_map(|i| if let Item::Image { area, .. } = i { Some(*area) } else { None }).unwrap();
    let y = |t: &str| runs(&layout.pages[0]).iter().find(|r| r.text.contains(t)).unwrap().origin.y;
    assert_eq!(area.bottom(), y("a"));
    assert!(y("next") > area.bottom());

    let float = Anchor::Floating {
        horizontal: (HorizontalFrom::Column, HorizontalAlign::Left),
        vertical: (VerticalFrom::Paragraph, VerticalAlign::Offset(Length::ZERO)),
        wrap: Wrap::Square,
        distance: rt_core::Insets::all(pt(6.0)),
        behind_text: false,
        z: 0,
    };
    let (inline, _) = picture(float);
    let doc = document([with_inline("", inline, &words(90))]);
    let layout = lay(&doc);
    let left = doc.sections[0].page.margins.left;
    let starts: Vec<(Length, Length)> = runs(&layout.pages[0]).iter().map(|r| (r.origin.x, r.origin.y)).collect();
    let top = starts[0].1;
    assert!(starts.iter().filter(|s| s.1 < top + pt(50.0)).all(|s| s.0 >= left + pt(106.0)));
    assert!(starts.iter().any(|s| s.0 == left && s.1 > top + pt(60.0)));
}

#[test]
fn text_frames_hold_text_of_their_own() {
    let (inline, _) = picture(Anchor::Inline);
    let Inline::Drawing(mut frame) = inline else { unreachable!() };
    frame.kind = DrawingKind::TextFrame { blocks: vec![block(text("inside"))], padding: rt_core::Insets::all(pt(3.0)), fill: None };
    let id = frame.id;
    let layout = lay(&document([with_inline("", Inline::Drawing(frame), "")]));
    assert_eq!(lines(&layout.pages[0]), ["inside"]);
    let at = Position { story: Story::Frame(id), path: vec![Step::Block(0)], offset: 2 };
    assert!(layout.caret(&at).is_some());
}

fn serif(t: &str, size: f64) -> Paragraph {
    let mut p = text(t);
    let props = CharProps { font: Some("Liberation Serif".into()), size: Some(pt(size)), ..CharProps::default() };
    p.runs.iter_mut().for_each(|r| r.props = props.clone());
    p.mark = props;
    p
}

/// First line of paragraphs as LibreOffice cut them: size, words, and how many it kept on the line.
const SHRUNK_BY_LIBREOFFICE: &[(f64, &str, usize)] = &[
    (
        12.0,
        "tes bleu les port nuit port vin nu me um mot nid nid port dos sud des matin mur mes des des lui nos vin nuit mot bleu mi ses me deux nu tes sol mot des lui tes nu lune bleu gai lune um",
        23,
    ),
    (
        16.0,
        "matin les nos mot port chat un vin lui dans nuit gai matin ses lui vos sol sud deux mur lui on in mes matin roi un ses nid me me on mur vin on nos sans nuit des um bon roi les um mes",
        17,
    ),
    (
        16.0,
        "in sol gai une des dos mi tes ses me nu bon les les me sous vos sous nos matin nid nid matin lune mot in lune in sous dos gai dans mi in sous nid bleu nos chat pour roi lune une bon nos",
        19,
    ),
    (
        16.0,
        "une sans dans mes ses deux sol mot sans mur mur sous lune sans un nos chat nuit les nuit mot dans sol sans sol gai des nu bleu lune mes nid deux deux vos sud gai in sans les um mur nuit une pour",
        15,
    ),
    (
        16.0,
        "des in gai nid nos un lui gai on sous in chat me roi on port dans sous sol mes une gai lune nuit bleu sud lui matin nos on nos chat un nos un um mes les lui matin dans sud me un bleu",
        18,
    ),
    (
        12.0,
        "mes des mot mi mur deux les me bleu un pour me ses vos vos tes vos tes sans nos lui in mi sous nu dos lui in vin sans nu dos des dos nos nos pour pour bleu lune matin dos pour tes um",
        23,
    ),
    (
        14.0,
        "pour on gai roi bleu roi um bleu mur me nu um on dans in sud vin sud lui roi les nos nu nid nid mur chat nid sud nos pour ses nuit sans lui on vos tes des deux bon mur mi mur matin",
        21,
    ),
    (
        16.0,
        "chat bon mes chat in tes sous une des nu nuit vin nos on deux sol une sud roi nu in les mur deux port vos sol pour mur nuit nid pour matin me sud matin mi sous nu les nu dans on nid matin",
        17,
    ),
];

#[test]
fn justified_word_documents_narrow_their_spaces_as_libreoffice_does() {
    for &(size, words, kept) in SHRUNK_BY_LIBREOFFICE {
        let mut p = serif(words, size);
        p.props.alignment = Some(Alignment::Justify);
        let mut doc = document([p]);
        doc.sections[0].page.margins = rt_core::Insets::all(pt(72.0));
        doc.sections[0].page.size.width = rt_core::Length::twips(11_906);
        let first = |doc: &Document| lines(&lay(doc).pages[0])[0].split_whitespace().count();
        let strict = first(&doc);
        doc.meta.custom.insert(rt_layout::SHRINK_JUSTIFIED.into(), "true".into());
        assert_eq!(first(&doc), kept, "{size} {words}");
        assert!(strict <= kept);
        // The narrowed line still ends at the margin.
        let layout = lay(&doc);
        let line = runs(&layout.pages[0])[0];
        // The space that ends a line hangs past it.
        let ink = line.glyphs.iter().filter(|g| !line.text[g.cluster as usize..].starts_with(' '));
        let right = line.origin.x + ink.map(|g| g.x + g.advance).max().unwrap_or_default();
        let margin = doc.sections[0].page.size.width - doc.sections[0].page.margins.right;
        assert!((right - margin).abs() < pt(1.5), "{right:?} {margin:?}");
    }
}

#[test]
fn only_word_2013_and_later_narrow_justified_spaces() {
    let &(size, words, kept) = &SHRUNK_BY_LIBREOFFICE[0];
    let first = |word: bool, mode: u16| {
        let mut p = serif(words, size);
        p.props.alignment = Some(Alignment::Justify);
        let mut doc = document([p]);
        doc.sections[0].page.margins = rt_core::Insets::all(pt(72.0));
        doc.sections[0].page.size.width = rt_core::Length::twips(11_906);
        doc.settings.compatibility = mode;
        if word {
            doc.meta.custom.insert(rt_layout::COLLAPSE_SPACING.into(), "true".into());
        }
        lines(&lay(&doc).pages[0])[0].split_whitespace().count()
    };
    assert_eq!(first(true, 15), kept);
    assert_eq!((first(true, 14), first(false, 15)), (kept - 1, kept - 1));
}

#[test]
fn word_documents_keep_the_larger_of_two_spaces() {
    let spaced = |before: f64, after: f64| {
        let mut p = serif("x", 12.0);
        (p.props.space_before, p.props.space_after) = (Some(pt(before)), Some(pt(after)));
        p.props.line_spacing = Some(LineSpacing::Proportional(1.0));
        p
    };
    let mut doc = document([spaced(0.0, 8.0), spaced(18.0, 0.0)]);
    let gap = |doc: &Document| {
        let layout = lay(doc);
        let runs = runs(&layout.pages[0]);
        (runs[1].origin.y - runs[0].origin.y).to_pt()
    };
    let summed = gap(&doc);
    doc.meta.custom.insert(rt_layout::COLLAPSE_SPACING.into(), "true".into());
    assert!((summed - gap(&doc) - 8.0).abs() < 0.01, "{summed} {}", gap(&doc));
}

#[test]
fn leaders_start_after_the_text_and_lines_of_dashes_fill_the_gap() {
    let leader = |leader| {
        let mut p = serif("bleu la de\t3", 12.0);
        p.props.tabs = Some(vec![TabStop { position: pt(453.55), align: TabAlign::End, leader }]);
        let mut doc = document([p]);
        doc.sections[0].page.margins = rt_core::Insets::all(pt(56.7));
        let layout = lay(&doc);
        let runs = runs(&layout.pages[0]);
        let find = |start: char| runs.iter().find(|r| r.text.starts_with(start)).map(|r| (*r).clone()).unwrap();
        let (text, number) = (find('b'), find('3'));
        let fill = runs.iter().find(|r| r.text.len() > 20).map(|r| (*r).clone()).unwrap();
        let end = text.origin.x + text.glyphs.iter().map(|g| g.advance).sum();
        let last = fill.origin.x + fill.glyphs.last().map_or(Length::ZERO, |g| g.x);
        (fill.glyphs.len(), (fill.origin.x - end).to_pt(), (number.origin.x - last).to_pt())
    };
    // The counts LibreOffice gives for this line.
    let (dots, at, rest) = leader(TabLeader::Dots);
    assert_eq!(dots, 133);
    assert!(at.abs() < 0.01 && rest > 3.0 && rest < 6.0, "{at} {rest}");
    let (_, at, rest) = leader(TabLeader::Dashes);
    assert!(at.abs() < 0.01 && rest < 4.0, "{at} {rest}");
}

#[test]
fn a_vertical_merge_is_cut_between_two_pages() {
    let mut table = Table::new(50, 2, pt(400.0));
    for (r, row) in table.rows.iter_mut().enumerate() {
        row.cells[0].merge = if r == 0 { CellMerge::Start } else { CellMerge::Continue };
        row.cells[1].blocks = vec![block(text(&format!("r{r}")))];
    }
    table.rows[0].cells[0].blocks = vec![block(text("merged"))];
    let mut doc = Document::new();
    doc.sections[0].blocks = vec![Arc::new(Block::Table(table)), block(text("end"))];
    let pages = all_text(&lay(&doc));
    assert_eq!(pages.len(), 2);
    assert!(pages[0].len() > 25, "the first rows stay on the first page");
    assert_eq!(pages.concat().iter().filter(|l| l.contains("merged")).count(), 1);
    assert!(pages[1].iter().any(|l| l == "r49"));
}

#[test]
fn the_empty_paragraph_closing_a_cell_after_a_table_takes_no_room() {
    let below = |closing: &str| {
        let mut outer = Table::new(1, 1, pt(300.0));
        let inner = Table::new(1, 1, pt(200.0));
        outer.rows[0].cells[0].blocks = vec![Arc::new(Block::Table(inner)), block(text(closing))];
        let mut doc = Document::new();
        doc.sections[0].blocks = vec![Arc::new(Block::Table(outer)), block(text("after"))];
        let layout = lay(&doc);
        runs(&layout.pages[0]).iter().find(|r| &*r.text == "after").map(|r| r.origin.y).unwrap()
    };
    assert!(below("") + pt(10.0) < below("x"));
}

#[test]
fn the_empty_paragraph_that_ends_a_section_of_word_takes_no_room() {
    let second_line = |first: Vec<Arc<Block>>, word: bool| {
        let mut doc = document([text("above")]);
        if word {
            doc.meta.custom.insert("rt:docx".into(), "true".into());
            doc.meta.custom.insert("rt:collapse-spacing".into(), "true".into());
        }
        doc.sections[0].blocks = first;
        let next = Section { start: SectionStart::Continuous, blocks: vec![block(text("below"))], ..Section::default() };
        doc.sections.push(next);
        let layout = lay(&doc);
        let y = lines(&layout.pages[0]).iter().position(|l| l == "below").and_then(|i| {
            let mut all = runs(&layout.pages[0]);
            all.sort_by_key(|r| (r.origin.y, r.origin.x));
            all.get(i).map(|r| r.origin.y)
        });
        y.unwrap()
    };
    let (above, mark) = (block(text("above")), block(text("")));
    let alone = second_line(vec![above.clone()], true);
    assert_eq!(second_line(vec![above.clone(), mark.clone()], true), alone);
    // OpenDocument gives it a line, and so does Word when the section holds nothing else.
    assert!(second_line(vec![above.clone(), mark.clone()], false) > alone);
    assert!(second_line(vec![above, block(text("")), mark], true) > alone);
}

#[test]
fn word_can_ask_for_both_spaces_between_two_paragraphs() {
    let second_line = |sum: bool| {
        let (mut first, mut second) = (text("above"), text("below"));
        (first.props.space_after, second.props.space_before) = (Some(pt(30.0)), Some(pt(20.0)));
        let mut doc = document([first, second]);
        doc.meta.custom.insert("rt:collapse-spacing".into(), "true".into());
        if sum {
            doc.meta.custom.insert("rt:add-spacing".into(), "true".into());
        }
        runs(&lay(&doc).pages[0]).iter().map(|r| r.origin.y).max().unwrap()
    };
    assert_eq!(second_line(true) - second_line(false), pt(20.0));
}

#[test]
fn a_thin_picture_alone_on_its_line_of_word_keeps_the_height_of_the_text() {
    let below = |word: bool| {
        let rule = Drawing {
            id: rt_core::NodeId::new(),
            kind: DrawingKind::Shape(Shape { kind: ShapeKind::Rectangle, fill: None, blocks: Vec::new() }),
            size: rt_core::Size::new(pt(100.0), pt(2.0)),
            anchor: Anchor::Inline,
            rotation: 0.0,
            flip_horizontal: false,
            flip_vertical: false,
            border: None,
            name: String::new(),
            description: String::new(),
        };
        let mut doc = document([with_inline("", Inline::Drawing(Box::new(rule)), ""), text("below")]);
        if word {
            doc.meta.custom.insert("rt:docx".into(), "true".into());
        }
        runs(&lay(&doc).pages[0]).iter().find(|r| &*r.text == "below").map(|r| r.origin.y).unwrap()
    };
    assert!(below(true) - below(false) > pt(5.0));
}

#[test]
fn a_table_of_word_starts_a_page_when_its_first_paragraph_asks_for_it() {
    let pages = |word: bool| {
        let mut table = Table::new(1, 1, pt(200.0));
        let mut first = text("inside");
        first.props.page_break_before = Some(true);
        table.rows[0].cells[0].blocks = vec![block(first)];
        let mut doc = document([text("above")]);
        doc.sections[0].blocks.push(Arc::new(Block::Table(table)));
        doc.sections[0].blocks.push(block(text("below")));
        if word {
            doc.meta.custom.insert("rt:docx".into(), "true".into());
        }
        lay(&doc).pages.len()
    };
    assert_eq!((pages(true), pages(false)), (2, 1));
}

#[test]
fn the_line_under_a_table_takes_room_before_the_next_text() {
    let below = |bottom: f64| {
        let mut table = Table::new(1, 1, pt(200.0));
        let line = Border { style: BorderStyle::Single, width: pt(bottom), color: Some(Color::BLACK), padding: Length::ZERO };
        table.rows[0].cells[0].borders.bottom = (bottom > 0.0).then_some(line);
        let mut doc = document([]);
        doc.sections[0].blocks = vec![Arc::new(Block::Table(table)), block(text("below"))];
        runs(&lay(&doc).pages[0]).iter().find(|r| &*r.text == "below").map(|r| r.origin.y).unwrap()
    };
    assert_eq!(below(6.0) - below(0.0), pt(6.0));
}

#[test]
fn a_column_break_opening_a_paragraph_of_word_keeps_its_space_above() {
    let heading = |space: f64| {
        let mut p = with_inline("", Inline::ColumnBreak, "heading");
        p.props.space_before = Some(pt(space));
        let mut doc = document([text("left"), p]);
        doc.sections[0].page.columns.count = 2;
        doc.meta.custom.insert("rt:docx".into(), "true".into());
        runs(&lay(&doc).pages[0]).iter().find(|r| &*r.text == "heading").map(|r| r.origin).unwrap()
    };
    assert_eq!(heading(30.0).y - heading(0.0).y, pt(30.0));
    assert!(heading(0.0).x > pt(200.0), "second column");
}

#[test]
fn a_text_frame_keeps_the_space_above_its_first_paragraph() {
    let inside = |space: f64| {
        let mut first = text("inside");
        first.props.space_before = Some(pt(space));
        let frame = Drawing {
            id: rt_core::NodeId::new(),
            kind: DrawingKind::TextFrame { blocks: vec![block(first)], padding: Default::default(), fill: None },
            size: rt_core::Size::new(pt(200.0), pt(100.0)),
            anchor: Anchor::Inline,
            rotation: 0.0,
            flip_horizontal: false,
            flip_vertical: false,
            border: None,
            name: String::new(),
            description: String::new(),
        };
        let doc = document([with_inline("", Inline::Drawing(Box::new(frame)), "")]);
        runs(&lay(&doc).pages[0]).iter().find(|r| &*r.text == "inside").map(|r| r.origin.y).unwrap()
    };
    assert_eq!(inside(24.0) - inside(0.0), pt(24.0));
}

#[test]
fn a_floating_frame_of_a_footer_is_drawn() {
    let frame = Drawing {
        id: rt_core::NodeId::new(),
        kind: DrawingKind::TextFrame { blocks: vec![block(text("afloat"))], padding: Default::default(), fill: None },
        size: rt_core::Size::new(pt(100.0), pt(40.0)),
        anchor: Anchor::Floating {
            horizontal: (HorizontalFrom::Margin, HorizontalAlign::Right),
            vertical: (VerticalFrom::Margin, VerticalAlign::Bottom),
            wrap: Wrap::Square,
            distance: Default::default(),
            behind_text: false,
            z: 0,
        },
        rotation: 0.0,
        flip_horizontal: false,
        flip_vertical: false,
        border: None,
        name: String::new(),
        description: String::new(),
    };
    let mut doc = document([text("body")]);
    doc.sections[0].page.footer.default = Some(vec![block(with_inline("", Inline::Drawing(Box::new(frame)), ""))]);
    let layout = lay(&doc);
    let at = runs(&layout.pages[0]).iter().find(|r| &*r.text == "afloat").map(|r| r.origin).unwrap();
    assert!(at.x > pt(300.0) && at.y > pt(700.0), "{at:?}");
}
