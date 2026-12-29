//! Reuse between two layouts, speed, and hostile documents.

mod build;

use build::*;
use rt_core::{Length, Size};
use rt_document::*;
use rt_fonts::FontStore;
use rt_layout::Engine;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn long_document(paragraphs: usize) -> Document {
    document((0..paragraphs).map(|i| text(&format!("{i} {}", words(40 + i % 30)))))
}

fn edit(doc: &mut Document, block: usize) {
    if let Block::Paragraph(p) = Arc::make_mut(&mut doc.sections[0].blocks[block]) {
        p.text.insert(0, 'X');
        p.normalize();
    }
}

#[test]
fn only_what_changed_is_laid_out_again() {
    let mut doc = long_document(200);
    let mut engine = Engine::new(FontStore::bundled());
    let before = engine.layout(&doc);
    assert_eq!(engine.shaped_paragraphs(), 200);
    assert!(before.pages.len() > 5);
    edit(&mut doc, 100);
    let after = engine.layout(&doc);
    assert_eq!(engine.shaped_paragraphs(), 1);
    assert!(Arc::ptr_eq(&before.pages[0], &after.pages[0]));
    let same = before.pages.iter().zip(&after.pages).filter(|(a, b)| Arc::ptr_eq(a, b)).count();
    assert!(same >= before.pages.len() - 2, "{same} of {}", before.pages.len());
    // A change of style redoes everything.
    Arc::make_mut(&mut doc.styles).default_char.size = Some(pt(12.0));
    engine.layout(&doc);
    assert_eq!(engine.shaped_paragraphs(), 200);
}

/// Run with `cargo test --release -- --ignored --nocapture` to measure.
/// Time this thread spent on a processor, which the load of the machine does not stretch.
fn cpu() -> Duration {
    let stat = std::fs::read_to_string("/proc/thread-self/schedstat").unwrap_or_default();
    Duration::from_nanos(stat.split_whitespace().next().and_then(|v| v.parse().ok()).unwrap_or(0))
}

/// Memory in use, in kB, where the system tells.
fn resident() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    status.lines().find_map(|l| l.strip_prefix("VmRSS:")).and_then(|v| v.split_whitespace().next()?.parse().ok()).unwrap_or(0)
}

#[test]
#[ignore = "a measure, meaningful only in release"]
fn editing_the_middle_of_500_pages() {
    let mut doc = long_document(5650);
    let before = resident();
    let start = Instant::now();
    let mut lazy = Engine::new(FontStore::bundled());
    let first = lazy.layout_for(&doc, Duration::from_millis(30)).pages.len();
    println!("first pages: {first} in {:?}", start.elapsed());
    drop(lazy);
    let mut engine = Engine::new(FontStore::bundled());
    let (start, spent) = (Instant::now(), cpu());
    let pages = engine.layout(&doc).pages.len();
    println!("first layout: {pages} pages in {:?} ({:?} of processor)", start.elapsed(), cpu() - spent);
    println!("memory taken by the layout: {} MB", (resident().saturating_sub(before)) / 1024);
    let mut times = Vec::new();
    for n in 0..15 {
        edit(&mut doc, 2825);
        let start = Instant::now();
        let layout = engine.layout(&doc);
        times.push(start.elapsed());
        assert!(layout.pages.len() >= pages, "{n}");
    }
    println!("each edit: {times:?}");
    times.sort();
    println!("after an edit: median {:?}, worst {:?}", times[times.len() / 2], times[times.len() - 1]);
    // The costlier cases: a paragraph added, and an edit that moves every page break after it.
    for (name, change) in [("insertion", words(8)), ("growth", words(400)), ("one line", words(14))] {
        doc.sections[0].blocks.insert(2825, block(text(&change)));
        let (start, spent) = (Instant::now(), cpu());
        engine.layout(&doc);
        println!("{name}: {:?} ({:?} of processor), {} paragraphs shaped", start.elapsed(), cpu() - spent, engine.shaped_paragraphs());
    }
    assert!(pages >= 500);
}

#[test]
fn hostile_values_give_pages_not_a_crash() {
    let huge = Length(i64::MAX);
    let mut p = text(&format!("a\tb {}", words(50)));
    p.props = ParaProps {
        indent_start: Some(huge),
        indent_first: Some(-huge),
        space_before: Some(huge),
        line_spacing: Some(LineSpacing::Proportional(f64::NAN)),
        tabs: Some(vec![TabStop { position: huge, align: TabAlign::End, leader: TabLeader::Dots }]),
        widows: Some(255),
        orphans: Some(255),
        ..ParaProps::default()
    };
    p.runs[0].props.size = Some(huge);
    p.runs[0].props.scale = Some(f64::INFINITY);
    p.runs[0].props.spacing = Some(-huge);
    let mut table = Table::new(1, 1, pt(100.0));
    table.rows[0].cells = vec![Cell { span: u16::MAX, ..Cell::default() }; 3000];
    table.props.indent = huge;
    table.rows[0].height = Some(huge);
    table.grid = vec![-huge; 3];
    let mut doc = document([p]);
    doc.sections[0].blocks.push(Arc::new(Block::Table(table)));
    doc.sections[0].page.size = Size::new(Length::ZERO, -huge);
    doc.sections[0].page.columns.count = 255;
    doc.sections[0].page.margins = rt_core::Insets::all(huge);
    let layout = Engine::new(FontStore::bundled()).layout(&doc);
    assert!(!layout.pages.is_empty() && layout.pages.len() < 1000);
}

#[test]
fn broken_runs_marks_and_nesting_do_not_crash() {
    let mut p = text("é text");
    p.runs = vec![Run { len: 1, style: None, props: CharProps::default() }, Run { len: 500, style: None, props: CharProps::default() }];
    p.marks.push(Mark { range: 1..900, kind: MarkKind::Bookmark { name: "b".into() } });
    p.text.push(OBJECT);
    let mut inner = Table::new(1, 1, pt(200.0));
    for _ in 0..60 {
        let mut outer = Table::new(1, 1, pt(200.0));
        outer.rows[0].cells[0].blocks = vec![Arc::new(Block::Table(inner)), block(text(""))];
        inner = outer;
    }
    let mut doc = document([p]);
    doc.sections[0].blocks.push(Arc::new(Block::Table(inner)));
    assert!(!Engine::new(FontStore::bundled()).layout(&doc).pages.is_empty());
}

#[test]
fn an_empty_section_list_gives_a_page() {
    let mut doc = document([]);
    assert_eq!(lay(&doc).pages.len(), 1);
    doc.sections.clear();
    assert_eq!(lay(&doc).pages.len(), 1);
}

/// A document with what makes pages depend on one another.
fn varied_document() -> Document {
    let mut doc = long_document(250);
    for (i, block) in doc.sections[0].blocks.iter_mut().enumerate() {
        if let Block::Paragraph(p) = Arc::make_mut(block) {
            p.props.keep_with_next = Some(i % 17 == 0);
            p.props.page_break_before = Some(i % 97 == 50);
            if i % 41 == 7 {
                p.marks.push(Mark { range: 0..1, kind: MarkKind::Bookmark { name: format!("b{i}") } });
                p.props.outline_level = Some(1);
            }
        }
    }
    let mut footer = text("page \u{FFFC} of \u{FFFC}");
    let field = |kind| Inline::Field(Field { kind, result: String::new() });
    footer.inlines = vec![field(FieldKind::PageNumber { format: None, offset: 0 }), field(FieldKind::PageCount)];
    doc.sections[0].page.footer.default = Some(vec![block(footer)]);
    doc
}

/// Whatever is reused, the result must be what a fresh engine gives.
#[test]
fn a_partial_layout_equals_a_full_one() {
    let mut doc = varied_document();
    let mut engine = Engine::new(FontStore::bundled());
    engine.layout(&doc);
    let mut seed: u64 = 7;
    for step in 0..24 {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let blocks = &mut doc.sections[0].blocks;
        let at = (seed >> 20) as usize % blocks.len();
        match step % 4 {
            0 => edit(&mut doc, at),
            1 => {
                if let Block::Paragraph(p) = Arc::make_mut(&mut blocks[at]) {
                    p.text.push_str(&words(120));
                    p.normalize();
                }
            }
            2 => blocks.insert(at, block(text(&words(1 + at % 50)))),
            _ => {
                blocks.remove(at);
            }
        }
        let partial = engine.layout(&doc);
        let full = Engine::new(FontStore::bundled()).layout(&doc);
        assert_eq!(partial.pages.len(), full.pages.len(), "step {step}");
        let differs = partial.pages.iter().zip(&full.pages).position(|(a, b)| a != b);
        assert_eq!(differs, None, "step {step}, block {at}");
        assert_eq!(partial.outline(), full.outline(), "step {step}");
        // The way back to the text follows the new block numbers.
        let last = Position::body(doc.sections[0].blocks.len() - 1, 1);
        assert_eq!(partial.caret(&last), full.caret(&last), "step {step}");
    }
}

#[test]
fn many_tabs_and_marks_stay_quick() {
    let mut p = text(&"\t".repeat(100_000));
    p.props.tabs = Some(vec![TabStop { position: pt(9000.0), align: TabAlign::Start, leader: TabLeader::None }]);
    let start = Instant::now();
    assert!(!lay(&document([p])).pages.is_empty());
    assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
}

/// Steps of a few milliseconds end where a single pass ends, and the first pages come before the end.
#[test]
fn a_layout_done_in_steps_equals_one_done_at_once() {
    let doc = varied_document();
    let full = Engine::new(FontStore::bundled()).layout(&doc);
    let mut engine = Engine::new(FontStore::bundled());
    let mut step = engine.layout_for(&doc, Duration::ZERO);
    assert!(!step.is_complete() && !step.pages.is_empty() && step.pages.len() < full.pages.len());
    assert!(step.caret(&Position::body(0, 0)).is_some());
    let mut steps = 1;
    while !step.is_complete() && steps < 1000 {
        let before = step.pages.len();
        step = engine.layout_for(&doc, Duration::ZERO);
        assert!(step.is_complete() || step.pages.len() > before, "step {steps} did not advance");
        steps += 1;
    }
    assert!(step.is_complete() && full.is_complete() && steps > 2);
    assert_eq!(step.pages.len(), full.pages.len());
    assert_eq!(step.pages.iter().zip(&full.pages).position(|(a, b)| a != b), None);
    assert_eq!(step.outline(), full.outline());
}

#[test]
fn a_document_changed_between_two_steps_is_taken_up() {
    let mut doc = varied_document();
    let mut engine = Engine::new(FontStore::bundled());
    for _ in 0..3 {
        engine.layout_for(&doc, Duration::ZERO);
    }
    edit(&mut doc, 0);
    let mut step = engine.layout_for(&doc, Duration::ZERO);
    for _ in 0..1000 {
        if step.is_complete() {
            break;
        }
        step = engine.layout_for(&doc, Duration::ZERO);
    }
    let full = Engine::new(FontStore::bundled()).layout(&doc);
    assert_eq!(step.pages.len(), full.pages.len());
    assert_eq!(step.pages.iter().zip(&full.pages).position(|(a, b)| a != b), None);
    // A change once complete still works.
    edit(&mut doc, 100);
    assert!(engine.layout(&doc).is_complete());
}
