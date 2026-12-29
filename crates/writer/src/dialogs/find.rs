//! Find and replace, a small window that leaves the document usable.

use super::title;
use crate::i18n::Lang;
use crate::theme::palette;
use crate::widgets::{self, icon_button};
use eframe::egui::{self, Align2, Key, RichText, TextEdit, Ui, vec2};
use lucide_icons::Icon;

#[derive(Default)]
pub struct Find {
    pub needle: String,
    pub replacement: String,
    pub match_case: bool,
    pub whole_word: bool,
    pub regex: bool,
    /// The regular expression cannot be read.
    pub invalid: bool,
    /// Matches found and the one selected, from 1.
    pub count: usize,
    pub current: usize,
    pub focus: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FindChange {
    /// The text or an option changed: search again from the caret.
    Query,
    Next,
    Previous,
    Replace,
    ReplaceAll,
    Close,
}

fn contents(ui: &mut Ui, find: &mut Find, lang: Lang) -> Option<FindChange> {
    let mut change = None;
    if title(ui, lang.pick("Rechercher et remplacer", "Find and replace"), lang) {
        change = Some(FindChange::Close);
    }
    let field = TextEdit::singleline(&mut find.needle).hint_text(lang.pick("Rechercher", "Find")).desired_width(f32::INFINITY).margin(7.0);
    let needle = ui.add(field);
    if std::mem::take(&mut find.focus) {
        needle.request_focus();
    }
    if needle.changed() {
        change = Some(FindChange::Query);
    }
    if needle.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
        change = Some(if ui.input(|i| i.modifiers.shift) { FindChange::Previous } else { FindChange::Next });
        needle.request_focus();
    }
    ui.horizontal(|ui| {
        let count = match (find.needle.is_empty(), find.count) {
            (true, _) => String::new(),
            _ if find.invalid => lang.pick("Expression non valide", "Invalid expression").to_owned(),
            (false, 0) => lang.pick("Aucun résultat", "No match").to_owned(),
            (false, n) => format!("{} / {n}", find.current),
        };
        ui.label(RichText::new(count).color(palette(ui.ctx()).muted).size(13.5));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_enabled_ui(find.count > 0, |ui| {
                if icon_button(ui, Icon::ChevronDown, lang.pick("Suivant", "Next"), false).clicked() {
                    change = Some(FindChange::Next);
                }
                if icon_button(ui, Icon::ChevronUp, lang.pick("Précédent", "Previous"), false).clicked() {
                    change = Some(FindChange::Previous);
                }
            });
        });
    });
    let field =
        TextEdit::singleline(&mut find.replacement).hint_text(lang.pick("Remplacer par", "Replace with")).desired_width(f32::INFINITY);
    ui.add(field.margin(7.0));
    ui.add_space(4.0);
    let case = ui.checkbox(&mut find.match_case, lang.pick("Respecter la casse", "Match case")).changed();
    let word = ui.checkbox(&mut find.whole_word, lang.pick("Mots entiers", "Whole words")).changed();
    let regex = ui.checkbox(&mut find.regex, lang.pick("Expression régulière", "Regular expression")).changed();
    if case || word || regex {
        change = Some(FindChange::Query);
    }
    ui.add_space(8.0);
    ui.add_enabled_ui(find.count > 0, |ui| {
        ui.horizontal(|ui| {
            if widgets::secondary(ui, lang.pick("Remplacer", "Replace")).clicked() {
                change = Some(FindChange::Replace);
            }
            if widgets::secondary(ui, lang.pick("Tout remplacer", "Replace all")).clicked() {
                change = Some(FindChange::ReplaceAll);
            }
        });
    });
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        change = Some(FindChange::Close);
    }
    change
}

impl Find {
    pub fn query(&self) -> rt_editor::Query {
        rt_editor::Query { pattern: self.needle.clone(), regex: self.regex, case_sensitive: self.match_case, whole_word: self.whole_word }
    }

    pub fn show(&mut self, ctx: &egui::Context, lang: Lang, top: f32) -> Option<FindChange> {
        let mut change = None;
        egui::Window::new("find").title_bar(false).resizable(false).anchor(Align2::RIGHT_TOP, vec2(-18.0, top)).show(ctx, |ui| {
            ui.set_width(300.0);
            change = contents(ui, self, lang);
        });
        change
    }
}
