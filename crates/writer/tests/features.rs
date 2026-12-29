//! Editing what is on screen: headers, notes, tables, pictures, review, structure and language.

mod common;

use common::*;
use eframe::egui::{self, Key, Modifiers, PointerButton, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use rt_document::{Block, Inline, MarkKind, Position, Story};
use rt_editor::Command;
use rt_writer::App;

const CTRL_ALT: Modifiers = Modifiers { alt: true, ctrl: true, shift: false, mac_cmd: false, command: true };

fn command(harness: &mut Harness<'static, App>, command: Command) {
    harness.state_mut().session.run(command);
    settle(harness);
}

fn story(harness: &Harness<'static, App>) -> Story {
    harness.state().session.range().head.story
}

/// A point of the first page, in points of the document.
fn on_page(harness: &Harness<'static, App>, x: f64, y: f64) -> egui::Pos2 {
    use rt_core::{Length, Rect};
    let at = Rect::new(Length::pt(x), Length::pt(y), Length::ZERO, Length::ZERO);
    harness.state().canvas.on_screen(0, at).expect("a page on screen").min
}

#[test]
fn every_insertion_can_be_undone() {
    let mut harness = start(None);
    write(&mut harness, "texte");
    let before = harness.state().session.doc().clone();
    let png = {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(4, 4).write_to(&mut bytes, image::ImageFormat::Png).expect("a picture");
        bytes.into_inner()
    };
    let media = Box::new(rt_document::Media { mime: "image/png".into(), bytes: png });
    let commands = [
        Command::InsertTable { rows: 2, columns: 2 },
        Command::InsertImage { media, width: rt_core::Length::cm(2.0), height: rt_core::Length::cm(2.0) },
        Command::InsertLink { url: "https://example.org".into(), title: String::new(), text: String::new() },
        Command::InsertNote(rt_document::NoteKind::Footnote),
        Command::ToggleList(rt_editor::ListKind::Bullets),
        Command::SectionBreak(rt_document::SectionStart::NewPage),
    ];
    for c in commands {
        let name = format!("{c:?}").chars().take(30).collect::<String>();
        command(&mut harness, c);
        assert_ne!(harness.state().session.doc(), &before, "{name} did nothing");
        press(&mut harness, Modifiers::COMMAND, Key::Z);
        // The note took the caret with it: come back to the text.
        assert_eq!(harness.state().session.doc().sections, before.sections, "{name} was not undone");
        assert!(harness.state().session.doc().notes.is_empty() && harness.state().session.doc().media.is_empty(), "{name} left something");
    }
}

#[test]
fn a_double_click_goes_into_the_header_and_back() {
    let mut harness = start(None);
    write(&mut harness, "corps");
    let top = on_page(&harness, 200.0, 30.0);
    click(&mut harness, top, 2);
    assert!(matches!(story(&harness), Story::Header { .. }), "{:?}", story(&harness));
    write(&mut harness, "En haut");
    harness.run_steps(40);
    let body = on_page(&harness, 200.0, 300.0);
    click(&mut harness, body, 1);
    assert!(matches!(story(&harness), Story::Header { .. }), "one click stays in the header");
    harness.run_steps(40);
    click(&mut harness, body, 2);
    assert_eq!(story(&harness), Story::Body);
    let header = harness.state().session.doc().sections[0].page.header.default.clone().expect("a header");
    assert_eq!(header[0].as_paragraph().map(|p| p.text.as_str()), Some("En haut"));
}

#[test]
fn a_footnote_is_written_in_the_page() {
    let mut harness = start(None);
    // The whole page is in sight, so that its foot can be clicked.
    harness.state_mut().canvas.set_zoom(0.5);
    write(&mut harness, "fait");
    press(&mut harness, CTRL_ALT, Key::F);
    assert!(matches!(story(&harness), Story::Note(_)));
    write(&mut harness, "la source");
    let note = harness.state().session.doc().notes.values().next().cloned().expect("a note");
    assert_eq!(note.blocks[0].as_paragraph().map(|p| p.text.as_str()), Some("la source"));
    press(&mut harness, Modifiers::NONE, Key::Escape);
    assert_eq!(story(&harness), Story::Body);
    // A click on the note at the foot of the page goes back into it.
    let at = harness
        .state()
        .canvas
        .layout
        .as_ref()
        .and_then(|l| l.text_areas(0).into_iter().find(|a| matches!(a.story, Story::Note(_))).map(|a| (a.area.origin.x, a.lines.0)));
    let (x, y) = at.expect("the note is on the page");
    harness.run_steps(40);
    let inside = on_page(&harness, x.to_pt() + 30.0, y.to_pt() + 5.0);
    click(&mut harness, inside, 1);
    assert!(matches!(story(&harness), Story::Note(_)));
}

fn table_of(harness: &Harness<'static, App>) -> rt_document::Table {
    let doc = harness.state().session.doc();
    let found = doc.sections[0].blocks.iter().find_map(|b| b.as_table());
    found.cloned().expect("a table")
}

#[test]
fn a_column_border_can_be_dragged() {
    let mut harness = start(None);
    command(&mut harness, Command::InsertTable { rows: 2, columns: 2 });
    let before = table_of(&harness).grid[0];
    let areas = harness.state().canvas.layout.as_ref().map(|l| l.text_areas(0)).unwrap_or_default();
    let first = areas.iter().find(|a| a.path.len() > 1).expect("a cell");
    let edge = harness.state().canvas.on_screen(0, first.area).expect("on screen");
    let from = pos2(edge.right(), edge.center().y);
    drag(&mut harness, from, from - vec2(60.0, 0.0));
    let after = table_of(&harness).grid[0];
    // 60 screen points are 45 points of the document.
    assert!((before.to_pt() - after.to_pt() - 45.0).abs() < 3.0, "{} -> {}", before.to_pt(), after.to_pt());
}

#[test]
fn the_context_menu_edits_the_table() {
    let mut harness = start(None);
    command(&mut harness, Command::InsertTable { rows: 2, columns: 2 });
    let at = caret_point(&harness, harness.state().session.range().head.clone());
    let secondary = |pressed| egui::Event::PointerButton { pos: at, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
    harness.event(egui::Event::PointerMoved(at));
    harness.step();
    harness.event(secondary(true));
    harness.step();
    harness.event(secondary(false));
    settle(&mut harness);
    harness.get_by_label_contains("Modifier le tableau").click();
    harness.run_steps(10);
    choose(&mut harness, "Insérer une ligne en dessous");
    assert_eq!(table_of(&harness).rows.len(), 3);
}

#[test]
fn cells_can_be_selected_and_merged() {
    let mut harness = start(None);
    command(&mut harness, Command::InsertTable { rows: 2, columns: 2 });
    for cell in ["a", "b", "c"] {
        write(&mut harness, cell);
        press(&mut harness, Modifiers::NONE, Key::Tab);
    }
    let cell = |row, cell| Position {
        path: vec![rt_document::Step::Block(0), rt_document::Step::Cell { row, cell }, rt_document::Step::Block(0)],
        ..Position::body(0, 0)
    };
    let (from, to) = (caret_point(&harness, cell(0, 0)), caret_point(&harness, cell(0, 1)));
    harness.run_steps(40);
    drag(&mut harness, from, to);
    assert_eq!(harness.state().session.editor().state().cells, Some((1, 2)));
    command(&mut harness, Command::MergeCells);
    assert_eq!(table_of(&harness).rows[0].cells.len(), 1);
}

fn picture(harness: &Harness<'static, App>) -> rt_document::Drawing {
    let doc = harness.state().session.doc();
    let inline = doc.sections[0].blocks.iter().filter_map(|b| b.as_paragraph()).flat_map(|p| &p.inlines);
    let found = inline.filter_map(|i| if let Inline::Drawing(d) = i { Some((**d).clone()) } else { None }).next();
    found.expect("a picture")
}

fn picture_on_screen(harness: &Harness<'static, App>) -> egui::Rect {
    let canvas = &harness.state().canvas;
    let (area, _) = canvas.layout.as_ref().and_then(|l| l.drawings(0).into_iter().next()).expect("laid out");
    canvas.on_screen(0, area).expect("on screen")
}

#[test]
fn a_picture_is_resized_moved_and_deleted_with_the_mouse() {
    let mut harness = start(None);
    write(&mut harness, "avant");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::new(200, 100).write_to(&mut png, image::ImageFormat::Png).expect("a picture");
    let media = Box::new(rt_document::Media { mime: "image/png".into(), bytes: png.into_inner() });
    command(&mut harness, Command::InsertImage { media, width: rt_core::Length::cm(4.0), height: rt_core::Length::cm(2.0) });
    let rect = picture_on_screen(&harness);
    click(&mut harness, rect.center(), 1);
    assert_eq!(harness.state().canvas.object, Some(picture(&harness).id));
    harness.run_steps(40);
    drag(&mut harness, rect.right_bottom(), rect.right_bottom() + vec2(rect.width() / 2.0, rect.height() / 2.0));
    let size = picture(&harness).size;
    assert!((size.width.to_cm() - 6.0).abs() < 0.2 && (size.height.to_cm() - 3.0).abs() < 0.1, "{size:?}");
    // Dragged to the start of the first line.
    harness.run_steps(40);
    let from = picture_on_screen(&harness).center();
    let to = caret_point(&harness, Position::body(0, 0));
    drag(&mut harness, from, to);
    let first = harness.state().session.doc().sections[0].blocks[0].clone();
    assert!(first.as_paragraph().is_some_and(|p| p.text.starts_with(rt_document::OBJECT)), "{first:?}");
    let rect = picture_on_screen(&harness);
    harness.run_steps(40);
    click(&mut harness, rect.center(), 1);
    press(&mut harness, Modifiers::NONE, Key::Delete);
    assert!(harness.state().canvas.layout.as_ref().is_some_and(|l| l.drawings(0).is_empty()));
    assert_eq!(text(&harness), "avant\n");
}

#[test]
fn a_comment_gets_a_reply_in_the_panel() {
    let mut harness = start(None);
    write(&mut harness, "chiffres");
    press(&mut harness, CTRL_ALT, Key::M);
    write(&mut harness, "à vérifier");
    choose(&mut harness, "Commenter");
    choose(&mut harness, "Répondre au commentaire");
    write(&mut harness, "c’est fait");
    choose(&mut harness, "Répondre");
    let doc = harness.state().session.doc();
    let replies: Vec<_> = doc.comments.values().filter(|c| c.parent.is_some()).collect();
    assert_eq!((doc.comments.len(), replies.len()), (2, 1));
    assert_eq!(text(&harness), "chiffres", "the reply did not go into the text");
    choose(&mut harness, "Marquer comme résolu");
    assert!(harness.state().session.doc().comments.values().any(|c| c.resolved));
}

#[test]
fn tracked_changes_are_accepted_or_rejected() {
    let mut harness = start(None);
    write(&mut harness, "un deux");
    press(&mut harness, Modifiers { shift: true, ..Modifiers::COMMAND }, Key::E);
    write(&mut harness, " trois");
    press(&mut harness, Modifiers::NONE, Key::Home);
    press(&mut harness, Modifiers::COMMAND, Key::Delete);
    let marked = |harness: &Harness<'static, App>| {
        let p = harness.state().session.doc().sections[0].blocks[0].as_paragraph().cloned().expect("a paragraph");
        p.marks.iter().filter(|m| matches!(m.kind, MarkKind::Revision(_))).count()
    };
    assert_eq!(marked(&harness), 2);
    choose(&mut harness, "Menu Révision");
    choose(&mut harness, "Tout refuser");
    assert_eq!((text(&harness).as_str(), marked(&harness)), ("un deux", 0));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    choose(&mut harness, "Menu Révision");
    choose(&mut harness, "Tout accepter");
    assert_eq!((text(&harness).as_str(), marked(&harness)), ("deux trois", 0));
}

#[test]
fn breaks_columns_page_numbers_and_contents() {
    let mut harness = start(None);
    command(&mut harness, Command::Style(rt_document::StyleId::heading(1)));
    write(&mut harness, "Titre");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    write(&mut harness, "texte");
    choose(&mut harness, "Menu Insérer");
    choose(&mut harness, "Saut de section (page suivante)");
    assert_eq!(harness.state().session.doc().sections.len(), 2);
    choose(&mut harness, "Menu Insérer");
    choose(&mut harness, "Deux colonnes");
    assert_eq!(harness.state().session.doc().sections[1].page.columns.count, 2);
    choose(&mut harness, "Menu Insérer");
    choose(&mut harness, "Numéros de page");
    let footer = harness.state().session.doc().sections[1].page.footer.default.clone().expect("a footer");
    let numbered = footer.iter().filter_map(|b| b.as_paragraph()).flat_map(|p| &p.inlines).any(|i| matches!(i, Inline::Field(_)));
    assert!(numbered && story(&harness) == Story::Body);
    press(&mut harness, Modifiers::COMMAND, Key::Home);
    choose(&mut harness, "Menu Insérer");
    choose(&mut harness, "Table des matières");
    let first = harness.state().session.doc().sections[0].blocks[0].clone();
    assert!(matches!(&*first, Block::Paragraph(p) if p.style.0 == "TOC1" && p.text.starts_with("Titre")), "{first:?}");
}

#[test]
fn a_misspelled_word_is_replaced_from_the_menu_and_a_learnt_one_accepted() {
    let mut harness = start(None);
    write(&mut harness, "bonjuor zorglub ");
    let check = |harness: &Harness<'static, App>, offset| {
        let state = harness.state();
        state.canvas.spelling.word_at(&state.session, &Position::body(0, offset)).expect("a word")
    };
    let word = check(&harness, 2);
    assert!(word.wrong && state_suggests(&harness, &word, "bonjour"));
    let ctx = harness.ctx.clone();
    harness.state_mut().perform(&ctx, rt_writer::action::Action::ReplaceWord(word.range, "bonjour".into()));
    settle(&mut harness);
    assert!(!check(&harness, 2).wrong);
    let unknown = check(&harness, 10);
    assert!(unknown.wrong);
    harness.state_mut().perform(&ctx, rt_writer::action::Action::LearnWord(unknown.text, unknown.language));
    settle(&mut harness);
    assert!(!check(&harness, 10).wrong);
    assert_eq!(harness.state().prefs.personal.len(), 1);
}

fn state_suggests(harness: &Harness<'static, App>, word: &rt_writer::spelling::Word, wanted: &str) -> bool {
    harness.state().canvas.spelling.suggest(word).iter().any(|s| s == wanted)
}

#[test]
fn autocorrection_is_undone_alone() {
    let mut harness = start(None);
    for c in "l'ami".chars() {
        write(&mut harness, &c.to_string());
    }
    assert!(text(&harness).ends_with("’ami"), "the apostrophe is curled: {:?}", text(&harness));
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    harness.run_steps(2);
    for c in [" ", "-", " "] {
        press(&mut harness, Modifiers::NONE, Key::End);
        write(&mut harness, c);
    }
    press(&mut harness, Modifiers::NONE, Key::Enter);
    for c in ["-", " "] {
        write(&mut harness, c);
    }
    let listed = |harness: &Harness<'static, App>| {
        let doc = harness.state().session.doc();
        doc.sections[0].blocks.last().and_then(|b| b.as_paragraph()).is_some_and(|p| doc.list_of(p).is_some())
    };
    assert!(listed(&harness), "a dash and a space start a list");
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert!(!listed(&harness));
    assert!(text(&harness).ends_with("\n- "), "{:?}", text(&harness));
}

#[test]
fn hyphenation_and_language_are_set_on_the_document() {
    let mut harness = start(None);
    choose(&mut harness, "Menu Révision");
    choose(&mut harness, "Coupure des mots");
    assert!(harness.state().session.doc().settings.hyphenate);
    harness.get_by_label("Français (France)").click();
    harness.run_steps(10);
    choose(&mut harness, "Anglais (Royaume-Uni)");
    assert_eq!(harness.state().session.doc().settings.language.0, "en-GB");
}
