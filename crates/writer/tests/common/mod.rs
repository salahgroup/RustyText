//! A harness around the application, shared by the tests.
#![allow(dead_code)] // Each test file uses its own share.

use eframe::egui::{self, Key, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use rt_document::Position;
use rt_writer::{App, Setup};
use std::path::PathBuf;
use std::time::Duration;

pub fn start(open: Option<PathBuf>) -> Harness<'static, App> {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .with_step_dt(1.0 / 60.0)
        .build_eframe(move |cc| App::new(cc, Setup { open, ..Setup::default() }));
    settle(&mut harness);
    harness
}

/// Runs frames until the pages match the document.
#[allow(clippy::panic)] // A test failure.
pub fn settle(harness: &mut Harness<'static, App>) {
    for _ in 0..400 {
        harness.run_steps(2);
        let app = harness.state();
        if app.canvas.idle(&app.session) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the pages never caught up with the document");
}

pub fn text(harness: &Harness<'static, App>) -> String {
    harness.state().session.doc().plain_text()
}

pub fn write(harness: &mut Harness<'static, App>, what: &str) {
    harness.event(egui::Event::Text(what.into()));
    settle(harness);
}

pub fn press(harness: &mut Harness<'static, App>, modifiers: Modifiers, key: Key) {
    harness.key_press_modifiers(modifiers, key);
    settle(harness);
}

pub fn click(harness: &mut Harness<'static, App>, at: Pos2, times: usize) {
    harness.event(egui::Event::PointerMoved(at));
    harness.step();
    for _ in 0..times {
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
            harness.step();
        }
    }
    settle(harness);
}

pub fn caret_point(harness: &Harness<'static, App>, at: Position) -> Pos2 {
    harness.state().canvas.screen_of(&at).expect("the position is on screen")
}

pub fn selected(harness: &Harness<'static, App>) -> String {
    let session = &harness.state().session;
    session.selected_text()
}

/// Clicks the control named so and waits for the result.
pub fn choose(harness: &mut Harness<'static, App>, label: &str) {
    harness.get_by_label(label).click();
    settle(harness);
}

pub fn drag(harness: &mut Harness<'static, App>, from: Pos2, to: Pos2) {
    let button = |pos, pressed| egui::Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    harness.event(egui::Event::PointerMoved(from));
    harness.step();
    harness.event(button(from, true));
    harness.step();
    harness.event(egui::Event::PointerMoved(to));
    harness.step();
    harness.event(button(to, false));
    settle(harness);
}
