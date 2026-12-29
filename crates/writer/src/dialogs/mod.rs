//! The windows of the application. They only report what the user chose; the application acts.

mod find;
mod forms;
mod welcome;

pub use find::{Find, FindChange};
pub use forms::{PageForm, PdfForm};

use crate::i18n::Lang;
use crate::theme::palette;
use crate::widgets::{self, icon_button};
use eframe::egui::{self, Key, RichText, Ui};
use lucide_icons::Icon;
use rt_document::{Metadata, PageSetup};
use std::path::PathBuf;

/// What waits for the answer to "save the changes?".
#[derive(Clone, PartialEq, Debug)]
pub enum Pending {
    New,
    Template(crate::templates::Template),
    Open,
    OpenRecent(PathBuf),
    OpenBytes(String, Vec<u8>),
    Close,
    Quit,
}

pub enum Dialog {
    Welcome,
    Link { url: String },
    Comment { text: String },
    Page(Box<PageForm>),
    Properties(Box<Metadata>),
    Pdf(PdfForm),
    Shortcuts,
    Unsaved(Pending),
    Recover(Vec<crate::recovery::Found>),
}

pub enum Outcome {
    Keep,
    Cancel,
    Act(crate::action::Action),
    Link(String),
    Comment(String),
    Page(Box<PageSetup>),
    Properties(Box<Metadata>),
    Pdf(PdfForm),
    SaveThen(Pending),
    DiscardThen(Pending),
    Recover(Vec<crate::recovery::Found>, bool),
}

/// Title with a close button; returns whether it was pressed.
pub fn title(ui: &mut Ui, text: &str, lang: Lang) -> bool {
    let mut closed = false;
    ui.horizontal(|ui| {
        ui.heading(text);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            closed = icon_button(ui, Icon::X, lang.pick("Fermer", "Close"), false).clicked();
        });
    });
    ui.add_space(8.0);
    closed
}

/// A right-aligned row that takes only its own height.
pub fn row(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    let size = egui::vec2(ui.available_width(), 36.0);
    ui.allocate_ui_with_layout(size, egui::Layout::right_to_left(egui::Align::Center), content);
}

/// The row of buttons at the bottom; returns (confirmed, cancelled).
pub fn answer(ui: &mut Ui, ok: &str, lang: Lang, enabled: bool) -> (bool, bool) {
    ui.add_space(14.0);
    let mut result = (false, false);
    row(ui, |ui| {
        let confirm = ui.add_enabled_ui(enabled, |ui| widgets::primary(ui, ok)).inner;
        result.0 = confirm.clicked() || (enabled && ui.input(|i| i.key_pressed(Key::Enter) && i.modifiers.command));
        result.1 = widgets::secondary(ui, lang.pick("Annuler", "Cancel")).clicked();
    });
    result
}

/// A focused one-line field; Enter confirms.
fn line(ui: &mut Ui, value: &mut String, hint: &str) -> bool {
    let field = egui::TextEdit::singleline(value).hint_text(hint).desired_width(f32::INFINITY).margin(8.0);
    let response = ui.add(field);
    let entered = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    if ui.memory(|m| m.focused().is_none()) {
        response.request_focus();
    }
    entered
}

fn paragraph_field(ui: &mut Ui, value: &mut String, hint: &str) {
    let field = egui::TextEdit::multiline(value).hint_text(hint).desired_width(f32::INFINITY).desired_rows(4).margin(8.0);
    let response = ui.add(field);
    if ui.memory(|m| m.focused().is_none()) {
        response.request_focus();
    }
}

const SHORTCUTS: [(&str, &str, &str); 22] = [
    ("Ctrl+N / O / S", "Nouveau, ouvrir, enregistrer", "New, open, save"),
    ("Ctrl+Maj+S", "Enregistrer sous", "Save as"),
    ("Ctrl+P", "Exporter en PDF", "Export to PDF"),
    ("Ctrl+W / Q", "Fermer, quitter", "Close, quit"),
    ("Ctrl+Z / Y", "Annuler, rétablir", "Undo, redo"),
    ("Ctrl+X / C / V", "Couper, copier, coller", "Cut, copy, paste"),
    ("Ctrl+Maj+V", "Coller sans mise en forme", "Paste without formatting"),
    ("Ctrl+A", "Tout sélectionner", "Select all"),
    ("Ctrl+F", "Rechercher et remplacer", "Find and replace"),
    ("Ctrl+B / I / U", "Gras, italique, souligné", "Bold, italic, underline"),
    ("Ctrl+[ / ]", "Réduire, agrandir la police", "Smaller, larger text"),
    ("Ctrl+L / E / R / J", "Gauche, centre, droite, justifié", "Left, centre, right, justified"),
    ("Ctrl+Alt+1…3, 0", "Titre 1 à 3, texte", "Heading 1 to 3, body text"),
    ("Ctrl+Maj+7 / 8", "Numérotation, puces", "Numbering, bullets"),
    ("Ctrl+M / Ctrl+Maj+M", "Retrait +, retrait −", "Indent, outdent"),
    ("Ctrl+K", "Lien", "Link"),
    ("Ctrl+Alt+F / M", "Note, commentaire", "Footnote, comment"),
    ("Ctrl+Entrée", "Saut de page", "Page break"),
    ("Maj+Entrée", "Saut de ligne", "Line break"),
    ("Ctrl+← →", "Mot précédent, suivant", "Previous, next word"),
    ("Ctrl+molette, Ctrl+0", "Zoom, 100 %", "Zoom, 100%"),
    ("Ctrl+F10", "Marques de mise en forme", "Formatting marks"),
];

fn shortcuts(ui: &mut Ui, lang: Lang) -> bool {
    let closed = title(ui, lang.pick("Raccourcis clavier", "Keyboard shortcuts"), lang);
    egui::ScrollArea::vertical().max_height(ui.ctx().content_rect().height() - 180.0).show(ui, |ui| {
        egui::Grid::new("shortcuts").num_columns(2).spacing([28.0, 9.0]).show(ui, |ui| {
            for (keys, fr, en) in SHORTCUTS {
                let keys = if lang == Lang::En { keys.replace("Maj", "Shift").replace("Entrée", "Enter") } else { keys.to_owned() };
                ui.label(RichText::new(keys).color(palette(ui.ctx()).muted));
                ui.label(lang.pick(fr, en));
                ui.end_row();
            }
        });
    });
    closed
}

fn body(ui: &mut Ui, dialog: &mut Dialog, lang: Lang, recent: &[PathBuf]) -> Outcome {
    match dialog {
        Dialog::Welcome => welcome::show(ui, lang, recent),
        Dialog::Link { url } => {
            let closed = title(ui, lang.pick("Insérer un lien", "Insert a link"), lang);
            let entered = line(ui, url, "https://");
            let (ok, cancel) = answer(ui, lang.pick("Insérer", "Insert"), lang, !url.trim().is_empty());
            match () {
                () if (ok || entered) && !url.trim().is_empty() => Outcome::Link(url.trim().to_owned()),
                () if cancel || closed => Outcome::Cancel,
                () => Outcome::Keep,
            }
        }
        Dialog::Comment { text } => {
            let closed = title(ui, lang.pick("Nouveau commentaire", "New comment"), lang);
            paragraph_field(ui, text, lang.pick("Votre commentaire", "Your comment"));
            let (ok, cancel) = answer(ui, lang.pick("Commenter", "Comment"), lang, !text.trim().is_empty());
            match () {
                () if ok => Outcome::Comment(text.clone()),
                () if cancel || closed => Outcome::Cancel,
                () => Outcome::Keep,
            }
        }
        Dialog::Page(form) => forms::page(ui, form, lang),
        Dialog::Properties(meta) => forms::properties(ui, meta, lang),
        Dialog::Pdf(form) => forms::pdf(ui, form, lang),
        Dialog::Shortcuts => {
            if shortcuts(ui, lang) {
                Outcome::Cancel
            } else {
                Outcome::Keep
            }
        }
        Dialog::Unsaved(pending) => forms::unsaved(ui, pending, lang),
        Dialog::Recover(found) => forms::recover(ui, found, lang),
    }
}

/// Shows the dialog over the application.
pub fn show(ctx: &egui::Context, dialog: &mut Dialog, lang: Lang, recent: &[PathBuf]) -> Outcome {
    let screen = ctx.content_rect().size();
    let wanted: f32 = match dialog {
        Dialog::Welcome => 760.0,
        Dialog::Shortcuts => 520.0,
        _ => 420.0,
    };
    let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(22).corner_radius(14);
    let dimmed = egui::Color32::from_black_alpha(90);
    let modal = egui::Modal::new(egui::Id::unique("dialog")).frame(frame).backdrop_color(dimmed).show(ctx, |ui| {
        ui.set_width(wanted.min(screen.x - 80.0));
        ui.set_max_height(screen.y - 80.0);
        body(ui, dialog, lang, recent)
    });
    let escaped = modal.is_top_modal && !modal.any_popup_open && ctx.input(|i| i.key_pressed(Key::Escape));
    // A question about unsaved or recovered work is never dismissed by a click outside.
    let outside = modal.backdrop_response.clicked() && !matches!(dialog, Dialog::Unsaved(_) | Dialog::Recover(_));
    match modal.inner {
        Outcome::Keep if escaped && !matches!(dialog, Dialog::Recover(_)) => Outcome::Cancel,
        Outcome::Keep if outside => Outcome::Cancel,
        other => other,
    }
}
