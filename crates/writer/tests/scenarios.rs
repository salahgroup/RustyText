//! A letter, a résumé and a report typed as a person would, saved, closed and opened again.

mod common;

use common::*;
use eframe::egui::{Key, Modifiers};
use egui_kittest::Harness;
use rt_document::{Block, Document, StyleId};
use rt_editor::{Command, ListKind};
use rt_files::Format;
use rt_writer::App;
use std::path::PathBuf;

/// What must survive a save: text, style, list, alignment and emphasis of every paragraph, cells included.
fn essence(doc: &Document) -> Vec<String> {
    fn walk(doc: &Document, blocks: &[std::sync::Arc<Block>], out: &mut Vec<String>) {
        for block in blocks {
            match &**block {
                Block::Paragraph(p) => {
                    let runs: String = p
                        .runs_with_ranges()
                        .map(|(range, run)| {
                            let f = doc.char_format(p, run);
                            let flags = format!("{}{}", if f.bold { "*" } else { "" }, if f.italic { "/" } else { "" });
                            format!("{flags}{}|", &p.text[range])
                        })
                        .collect();
                    let format = doc.para_format(p);
                    let list = doc.list_of(p).is_some();
                    out.push(format!("{} {:?} list={list} {runs}", p.style.0, format.alignment));
                }
                Block::Table(t) => {
                    out.push(format!("table {}x{}", t.rows.len(), t.grid.len()));
                    t.rows.iter().flat_map(|r| &r.cells).for_each(|c| walk(doc, &c.blocks, out));
                }
            }
        }
    }
    let mut out = Vec::new();
    doc.sections.iter().for_each(|s| walk(doc, &s.blocks, &mut out));
    out
}

fn run(harness: &mut Harness<'static, App>, command: Command) {
    harness.state_mut().session.run(command);
    settle(harness);
}

fn line(harness: &mut Harness<'static, App>, what: &str) {
    write(harness, what);
    press(harness, Modifiers::NONE, Key::Enter);
}

/// A mistake typed and taken back with Backspace.
fn mistake(harness: &mut Harness<'static, App>) {
    write(harness, "xq");
    press(harness, Modifiers::NONE, Key::Backspace);
    press(harness, Modifiers::NONE, Key::Backspace);
}

fn letter(harness: &mut Harness<'static, App>) {
    line(harness, "Camille Martin");
    line(harness, "12, rue des Lilas, 69003 Lyon");
    press(harness, Modifiers::COMMAND, Key::R);
    line(harness, "Lyon, le 4 janvier 2027");
    press(harness, Modifiers::COMMAND, Key::L);
    press(harness, Modifiers::COMMAND, Key::B);
    write(harness, "Objet : demande de rendez-vous");
    press(harness, Modifiers::COMMAND, Key::B);
    press(harness, Modifiers::NONE, Key::Enter);
    mistake(harness);
    line(harness, "Madame, Monsieur,");
    press(harness, Modifiers::COMMAND, Key::J);
    line(harness, "Je souhaiterais vous rencontrer afin de vous présenter mon projet, à la date qui vous conviendra.");
    write(harness, "Je vous prie d’agréer mes salutations distinguées.");
    // Undone and redone.
    press(harness, Modifiers::COMMAND, Key::Z);
    press(harness, Modifiers::COMMAND, Key::Y);
}

fn resume(harness: &mut Harness<'static, App>) {
    run(harness, Command::Style(StyleId::from("Title")));
    line(harness, "Camille Martin");
    run(harness, Command::Style(StyleId::heading(1)));
    line(harness, "Expérience");
    run(harness, Command::ToggleList(ListKind::Bullets));
    line(harness, "Pilotage d’une équipe de six personnes");
    mistake(harness);
    line(harness, "Douze projets par an");
    press(harness, Modifiers::NONE, Key::Enter);
    run(harness, Command::Style(StyleId::heading(1)));
    line(harness, "Formation");
    press(harness, Modifiers::COMMAND, Key::I);
    write(harness, "Master en gestion de projet, université Lyon 2");
}

fn report(harness: &mut Harness<'static, App>) {
    for chapter in 1..=10 {
        run(harness, Command::Style(StyleId::heading(1)));
        line(harness, &format!("Chapitre {chapter}"));
        line(harness, &"Les équipes ont tenu leurs engagements tout en améliorant la qualité. ".repeat(6));
        mistake(harness);
        write(harness, "Le bilan reste positif.");
        if chapter == 3 {
            press(harness, Modifiers::NONE, Key::Enter);
            run(harness, Command::InsertTable { rows: 2, columns: 3 });
            for cell in ["Indicateur", "2025", "2026", "Clients", "1 240", "1 610"] {
                write(harness, cell);
                if cell != "1 610" {
                    press(harness, Modifiers::NONE, Key::Tab);
                }
            }
            press(harness, Modifiers::COMMAND, Key::End);
        }
        if chapter < 10 {
            press(harness, Modifiers::COMMAND, Key::Enter);
        }
    }
}

/// Types into an empty file, saves, closes the application, opens the file again and compares.
fn round_trip(name: &str, format: Format, type_it: fn(&mut Harness<'static, App>)) {
    let dir = std::env::temp_dir().join(format!("rt-scenario-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a temporary folder");
    let path: PathBuf = dir.join(format!("{name}.{}", format.extension()));
    std::fs::write(&path, rt_files::save(&Document::new(), format).expect("an empty file")).expect("written");
    let mut harness = start(Some(path.clone()));
    type_it(&mut harness);
    settle(&mut harness);
    press(&mut harness, Modifiers::COMMAND, Key::S);
    assert!(!harness.state().session.dirty(), "{name} {format:?} was not saved");
    let written = essence(harness.state().session.doc());
    let pages = harness.state().canvas.page_count();
    drop(harness);
    let reopened = start(Some(path));
    let read = essence(reopened.state().session.doc());
    for (i, (a, b)) in written.iter().zip(&read).enumerate() {
        assert_eq!(a, b, "{name} {format:?}, paragraph {i}");
    }
    assert_eq!(written.len(), read.len(), "{name} {format:?}: {:?}", read.last());
    assert_eq!(reopened.state().canvas.page_count(), pages);
    if name == "report" {
        assert!(pages >= 10, "{pages} pages");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_letter_survives_docx_and_odt() {
    round_trip("letter", Format::Docx, letter);
    round_trip("letter", Format::Odt, letter);
}

#[test]
fn a_resume_survives_docx_and_odt() {
    round_trip("resume", Format::Docx, resume);
    round_trip("resume", Format::Odt, resume);
}

#[test]
fn a_ten_page_report_survives_docx_and_odt() {
    round_trip("report", Format::Docx, report);
    round_trip("report", Format::Odt, report);
}

#[test]
fn a_new_document_is_offered_as_docx() {
    let harness = start(None);
    assert_eq!(harness.state().session.format, Format::Docx);
}

#[test]
fn a_page_break_starts_the_next_page_at_its_top_and_keeps_the_styles_apart() {
    let mut harness = start(None);
    write(&mut harness, "avant");
    press(&mut harness, Modifiers::COMMAND, Key::Enter);
    run(&mut harness, Command::Style(StyleId::heading(1)));
    write(&mut harness, "après");
    let state = harness.state();
    let layout = state.canvas.layout.as_ref().expect("a layout");
    let (page, caret) = layout.caret(&state.session.range().head).expect("a caret");
    let (body, _) = layout.body_area(page).expect("a page");
    assert_eq!(page, 1);
    // The heading keeps its space above, but no empty line.
    assert!(caret.origin.y - body.origin.y < rt_core::Length::pt(20.0), "{:?} {:?}", caret.origin.y, body.origin.y);
    let first = state.session.doc().sections[0].blocks[0].as_paragraph().expect("a paragraph");
    assert_eq!(first.style, StyleId::normal());
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    press(&mut harness, Modifiers::COMMAND, Key::Z);
    assert_eq!((text(&harness).as_str(), harness.state().canvas.page_count()), ("avant", 1), "the break undoes in one step");
}
