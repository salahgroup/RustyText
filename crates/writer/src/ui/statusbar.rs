//! Page, word count, language and zoom.

use crate::action::Action;
use crate::i18n::{DOCUMENT_LANGUAGES, Lang};
use crate::theme::palette;
use crate::view::{MAX_ZOOM, MIN_ZOOM};
use crate::widgets::{self, icon_button};
use eframe::egui::{self, Align, Layout, Popup, RichText, Ui};
use lucide_icons::Icon;

pub struct Status {
    pub page: usize,
    pub pages: usize,
    pub words: usize,
    pub characters: usize,
    pub selected_words: usize,
    pub language: String,
    pub zoom: f32,
}

pub enum Change {
    Act(Action),
    Language(&'static str),
}

pub fn show(ui: &mut Ui, status: &Status, lang: Lang) -> Vec<Change> {
    let mut out = Vec::new();
    let p = palette(ui.ctx());
    let small = |text: String| RichText::new(text).size(13.0).color(p.muted);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        let narrow = ui.available_width() < 640.0;
        ui.label(small(format!("{} {} / {}", lang.pick("Page", "Page"), status.page, status.pages)));
        let words = if status.selected_words > 0 {
            format!("{} / {} {}", status.selected_words, status.words, lang.pick("mots", "words"))
        } else {
            // French keeps the singular for none, English does not.
            let unit = match (lang, status.words) {
                (Lang::Fr, 0 | 1) => "mot",
                (Lang::En, 1) => "word",
                _ => lang.pick("mots", "words"),
            };
            format!("{} {unit}", status.words)
        };
        ui.label(small(words)).on_hover_text(format!("{} {}", status.characters, lang.pick("caractères", "characters")));
        if !narrow {
            let button = ui.add(egui::Button::new(small(lang.language_name(&status.language))).frame(false));
            Popup::menu(&button).show(|ui| {
                ui.set_width(220.0);
                for tag in DOCUMENT_LANGUAGES {
                    if widgets::menu_item(ui, None, &lang.language_name(tag), "", tag == status.language).clicked() {
                        out.push(Change::Language(tag));
                    }
                }
            });
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if icon_button(ui, Icon::ZoomIn, lang.pick("Agrandir", "Zoom in"), false).clicked() {
                out.push(Change::Act(Action::ZoomBy(1.1)));
            }
            let mut percent = status.zoom * 100.0;
            if !narrow {
                ui.spacing_mut().slider_width = 130.0;
                ui.visuals_mut().widgets.inactive.bg_fill = p.border;
                ui.visuals_mut().slider_trailing_fill = true;
                let slider = egui::Slider::new(&mut percent, MIN_ZOOM * 100.0..=MAX_ZOOM * 100.0).logarithmic(true).show_value(false);
                let response = ui.add(slider);
                response.widget_info(|| egui::WidgetInfo::slider(true, f64::from(percent), "Zoom"));
                if response.changed() {
                    out.push(Change::Act(Action::ZoomTo(percent / 100.0)));
                }
            }
            if icon_button(ui, Icon::ZoomOut, lang.pick("Réduire", "Zoom out"), false).clicked() {
                out.push(Change::Act(Action::ZoomBy(1.0 / 1.1)));
            }
            let value = small(format!("{:.0} %", status.zoom * 100.0));
            if ui.add(egui::Button::new(value).frame(false)).on_hover_text("100 %").clicked() {
                out.push(Change::Act(Action::ZoomTo(1.0)));
            }
            if icon_button(ui, Icon::MoveHorizontal, lang.pick("Largeur de page", "Page width"), false).clicked() {
                out.push(Change::Act(Action::FitWidth));
            }
            if icon_button(ui, Icon::Pilcrow, lang.pick("Marques de mise en forme", "Formatting marks"), false).clicked() {
                out.push(Change::Act(Action::ToggleMarks));
            }
        });
    });
    out
}
