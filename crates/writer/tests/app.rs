//! The application driven like a user would, without a screen.

mod common;

use common::*;
use eframe::egui::{self, Key, Modifiers, PointerButton};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use rt_document::Position;
use rt_editor::Command;
use rt_writer::{App, Setup};
use std::path::PathBuf;

#[test]
fn typing_formatting_and_undo() {
    let mut harness = start(None);
    write(&mut harness, "Bonjour");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    press(&mut harness, Modifiers::COMMAND, Key::B);
    write(&mut harness, "gras");
    assert_eq!(text(&harness), "Bonjour\ngras");
    let doc = harness.state().session.doc();
    let second = doc.paragraph(&Position::body(1, 0)).expect("a second paragraph");
    assert!(doc.char_format(second, &second.runs[0]).bold);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!(text(&harness), "Bonjour\n");
    press(&mut harness, Modifiers::COMMAND, Key::Y);
    assert_eq!(text(&harness), "Bonjour\ngras");
}

#[test]
fn composed_text_arrives_once() {
    let mut harness = start(None);
    harness.event(egui::Event::Ime(egui::ImeEvent::Preedit { text: "^".into(), active_range_chars: None }));
    settle(&mut harness);
    assert_eq!((text(&harness).as_str(), harness.state().canvas.preedit.as_str()), ("", "^"));
    harness.event(egui::Event::Ime(egui::ImeEvent::Commit("ê".into())));
    settle(&mut harness);
    assert_eq!((text(&harness).as_str(), harness.state().canvas.preedit.as_str()), ("ê", ""));
}

#[test]
fn toolbar_buttons_act_on_the_selection() {
    let mut harness = start(None);
    write(&mut harness, "un deux");
    press(&mut harness, Modifiers::COMMAND, Key::A);
    harness.get_by_label("Italique (Ctrl+I)").click();
    settle(&mut harness);
    harness.get_by_label("Puces").click();
    settle(&mut harness);
    harness.get_by_label("Centrer").click();
    settle(&mut harness);
    let doc = harness.state().session.doc();
    let p = doc.paragraph(&Position::body(0, 0)).expect("a paragraph");
    assert!(doc.char_format(p, &p.runs[0]).italic);
    assert!(doc.list_of(p).is_some());
    assert_eq!(doc.para_format(p).alignment, rt_document::Alignment::Center);
}

#[test]
fn clicks_place_the_caret_and_select() {
    let mut harness = start(None);
    write(&mut harness, "alpha beta gamma");
    let inside_beta = caret_point(&harness, Position::body(0, 8));
    click(&mut harness, inside_beta, 1);
    assert_eq!(harness.state().session.range().head, Position::body(0, 8));
    // Later than the double-click delay of the first click.
    harness.run_steps(40);
    click(&mut harness, inside_beta, 2);
    assert_eq!(selected(&harness), "beta");
    harness.run_steps(40);
    click(&mut harness, inside_beta, 3);
    assert_eq!(selected(&harness), "alpha beta gamma");
}

#[test]
fn arrows_and_words() {
    let mut harness = start(None);
    write(&mut harness, "alpha beta");
    press(&mut harness, Modifiers::NONE, Key::Home);
    press(&mut harness, Modifiers::COMMAND, Key::ArrowRight);
    assert_eq!(harness.state().session.range().head.offset, 6);
    press(&mut harness, Modifiers::SHIFT, Key::End);
    assert_eq!(selected(&harness), "beta");
    press(&mut harness, Modifiers::NONE, Key::Delete);
    press(&mut harness, Modifiers::COMMAND, Key::Backspace);
    assert_eq!(text(&harness), "");
}

#[test]
fn unsaved_work_is_not_lost_without_asking() {
    let mut harness = start(None);
    write(&mut harness, "précieux");
    press(&mut harness, Modifiers::COMMAND, Key::N);
    harness.get_by_label("Annuler").click();
    settle(&mut harness);
    assert_eq!(text(&harness), "précieux");
    press(&mut harness, Modifiers::COMMAND, Key::N);
    harness.get_by_label("Ne pas enregistrer").click();
    settle(&mut harness);
    assert_eq!(text(&harness), "");
    assert!(!harness.state().session.dirty());
}

#[test]
fn a_file_opens_is_edited_and_saved() {
    let dir = std::env::temp_dir().join(format!("rt-writer-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a temporary folder");
    let path = dir.join("note.txt");
    std::fs::write(&path, "ligne").expect("a test file");
    let mut harness = start(Some(path.clone()));
    assert_eq!(text(&harness), "ligne");
    assert!(!harness.state().session.dirty());
    press(&mut harness, Modifiers::NONE, Key::End);
    write(&mut harness, " ajoutée");
    assert!(harness.state().session.dirty());
    press(&mut harness, Modifiers::COMMAND, Key::S);
    assert_eq!(std::fs::read_to_string(&path).ok().as_deref(), Some("ligne ajoutée\n"));
    assert!(!harness.state().session.dirty());
    assert_eq!(harness.state().prefs.recent, std::slice::from_ref(&path));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn replace_all_from_the_search_window() {
    let mut harness = start(None);
    write(&mut harness, "chat noir, chat gris");
    press(&mut harness, Modifiers::COMMAND, Key::F);
    write(&mut harness, "chat");
    assert_eq!(harness.state().find.as_ref().map(|f| f.count), Some(2));
    let find = harness.state_mut().find.as_mut().expect("the search window");
    find.replacement = "chien".into();
    harness.get_by_label("Tout remplacer").click();
    settle(&mut harness);
    assert_eq!(text(&harness), "chien noir, chien gris");
}

#[test]
fn zoom_and_interface_language() {
    let mut harness = start(None);
    press(&mut harness, Modifiers::COMMAND, Key::Plus);
    assert!((harness.state().canvas.zoom - 1.1).abs() < 0.001);
    harness.state_mut().canvas.set_zoom(90.0);
    assert_eq!(harness.state().canvas.zoom, rt_writer::view::MAX_ZOOM);
    press(&mut harness, Modifiers::COMMAND, Key::Num0);
    assert_eq!(harness.state().canvas.zoom, 1.0);
    harness.get_by_label("Interface in English").click();
    settle(&mut harness);
    harness.get_by_label("File menu");
}

#[test]
fn a_dialog_takes_the_keyboard() {
    let mut harness = start(None);
    write(&mut harness, "voir ");
    press(&mut harness, Modifiers::COMMAND, Key::K);
    write(&mut harness, "https://example.org");
    assert_eq!(text(&harness), "voir ", "the address must not go into the document");
    press(&mut harness, Modifiers::NONE, Key::Enter);
    assert_eq!(text(&harness), "voir https://example.org");
    write(&mut harness, "!");
    assert_eq!(text(&harness), "voir https://example.org!", "the document has the keyboard again");
}

#[test]
fn typing_keeps_the_screen_up_to_date_at_high_zoom() {
    let mut harness = start(None);
    harness.state_mut().canvas.set_zoom(4.0);
    for letter in ["a", "b", "c", "d", "e"] {
        harness.event(egui::Event::Text(letter.into()));
        harness.step();
    }
    settle(&mut harness);
    assert_eq!(text(&harness), "abcde");
}

#[test]
fn a_long_document_scrolls_with_the_caret() {
    let mut harness = start(None);
    for _ in 0..3 {
        write(&mut harness, "page");
        press(&mut harness, Modifiers::COMMAND, Key::Enter);
    }
    write(&mut harness, "fin");
    harness.run_steps(30);
    assert_eq!(harness.state().canvas.page_count(), 4);
    assert_eq!(harness.state().canvas.current_page, 3);
    press(&mut harness, Modifiers::COMMAND, Key::Home);
    harness.run_steps(30);
    assert_eq!(harness.state().canvas.current_page, 0);
}

#[test]
fn the_wheel_zooms_with_control() {
    let mut harness = start(None);
    harness.event(egui::Event::PointerMoved(egui::pos2(500.0, 400.0)));
    harness.step();
    harness.event(egui::Event::Zoom(1.5));
    settle(&mut harness);
    assert!((harness.state().canvas.zoom - 1.5).abs() < 0.01);
}

#[test]
fn copy_and_paste_keep_the_format() {
    let mut harness = start(None);
    press(&mut harness, Modifiers::COMMAND, Key::B);
    write(&mut harness, "fort");
    press(&mut harness, Modifiers::COMMAND, Key::B);
    press(&mut harness, Modifiers::COMMAND, Key::A);
    harness.event(egui::Event::Copy);
    settle(&mut harness);
    press(&mut harness, Modifiers::NONE, Key::End);
    press(&mut harness, Modifiers::NONE, Key::Enter);
    harness.event(egui::Event::Paste("fort".into()));
    settle(&mut harness);
    let doc = harness.state().session.doc();
    let pasted = doc.paragraph(&Position::body(1, 0)).expect("a pasted paragraph");
    assert_eq!(pasted.text, "fort");
    assert!(doc.char_format(pasted, &pasted.runs[0]).bold);
    harness.event(egui::Event::Paste("un\r\ndeux".into()));
    settle(&mut harness);
    assert_eq!(text(&harness), "fort\nfortun\ndeux");
}

#[test]
fn tab_walks_through_a_table() {
    let mut harness = start(None);
    harness.get_by_label("Tableau").click();
    settle(&mut harness);
    harness.state_mut().session.run(Command::InsertTable { rows: 2, columns: 2 });
    settle(&mut harness);
    press(&mut harness, Modifiers::NONE, Key::Escape);
    for cell in ["a", "b", "c"] {
        write(&mut harness, cell);
        press(&mut harness, Modifiers::NONE, Key::Tab);
    }
    write(&mut harness, "d");
    assert_eq!(text(&harness), "a\nb\nc\nd\n");
    press(&mut harness, Modifiers::SHIFT, Key::Tab);
    press(&mut harness, Modifiers::NONE, Key::Home);
    write(&mut harness, "!");
    assert_eq!(text(&harness), "a\nb\n!c\nd\n");
}

#[test]
fn dragging_the_ruler_sets_the_indent() {
    let mut harness = start(None);
    let (left, width) = harness.state().canvas.page_span.expect("a page on screen");
    // 2.5 cm of margin on a 21 cm page.
    let from = egui::pos2(left + width * 2.5 / 21.0, 103.0);
    let to = from + egui::vec2(width * 2.0 / 21.0, 0.0);
    harness.event(egui::Event::PointerMoved(from));
    harness.step();
    harness.event(egui::Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    harness.step();
    harness.event(egui::Event::PointerMoved(to));
    harness.step();
    harness.event(egui::Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    settle(&mut harness);
    let doc = harness.state().session.doc();
    let indent = doc.para_format(doc.paragraph(&Position::body(0, 0)).expect("a paragraph")).indent_start;
    assert!((indent.to_cm() - 2.0).abs() < 0.2, "indent is {} cm", indent.to_cm());
}

#[test]
fn work_comes_back_after_a_crash() {
    let dir = std::env::temp_dir().join(format!("rt-writer-crash-{}", std::process::id()));
    let open = |dir: PathBuf| {
        let mut harness = Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .with_step_dt(0.25)
            .build_eframe(move |cc| App::new(cc, Setup { recovery: Some(dir), ..Setup::default() }));
        settle(&mut harness);
        harness
    };
    let mut first = open(dir.clone());
    write(&mut first, "jamais enregistré");
    first.run_steps(60);
    // Dropping without closing is what a crash leaves behind.
    drop(first);
    let mut second = open(dir.clone());
    second.get_by_label("Récupérer").click();
    settle(&mut second);
    assert_eq!(text(&second), "jamais enregistré");
    assert!(second.state().session.dirty());
    let copies = std::fs::read_dir(&dir).into_iter().flatten().flatten();
    assert_eq!(copies.filter(|e| e.path().extension().is_some_and(|x| x == "rorec")).count(), 1);
    let _ = std::fs::remove_dir_all(dir);
}
