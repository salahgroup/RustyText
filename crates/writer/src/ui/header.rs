//! The top bar: file menu, document name, undo and display settings.

use super::{Current, menus};
use crate::action::Action;
use crate::i18n::Lang;
use crate::theme::{self, palette};
use crate::widgets::{self, icon_button};
use eframe::egui::{self, Align, CornerRadius, FontId, Layout, Popup, RichText, Ui, vec2};
use lucide_icons::Icon;

fn file_menu(ui: &mut Ui, lang: Lang, out: &mut Vec<Action>) {
    ui.set_width(270.0);
    let groups = [
        vec![
            (Icon::FilePlus, lang.pick("Nouveau", "New"), "Ctrl+N", Action::New),
            (Icon::LayoutTemplate, lang.pick("Modèles et récents", "Templates and recent"), "", Action::Welcome),
            (Icon::FolderOpen, lang.pick("Ouvrir…", "Open…"), "Ctrl+O", Action::Open),
            (Icon::Save, lang.pick("Enregistrer", "Save"), "Ctrl+S", Action::Save),
            (Icon::SaveAll, lang.pick("Enregistrer sous…", "Save as…"), "Ctrl+Maj+S", Action::SaveAs),
        ],
        vec![
            (Icon::FileDown, lang.pick("Exporter en PDF…", "Export to PDF…"), "Ctrl+P", Action::ExportPdf),
            (Icon::Ruler, lang.pick("Format de page…", "Page setup…"), "", Action::PageSetup),
            (Icon::Info, lang.pick("Propriétés…", "Properties…"), "", Action::Properties),
        ],
        vec![
            (Icon::Keyboard, lang.pick("Raccourcis clavier", "Keyboard shortcuts"), "F1", Action::Shortcuts),
            (Icon::X, lang.pick("Fermer le document", "Close document"), "Ctrl+W", Action::Close),
        ],
    ];
    for (i, items) in groups.into_iter().enumerate() {
        if i > 0 {
            ui.separator();
        }
        for (icon, label, keys, action) in items {
            let keys = if lang == Lang::En { keys.replace("Maj", "Shift") } else { keys.to_owned() };
            if widgets::menu_item(ui, Some(icon), label, &keys, false).clicked() {
                out.push(action);
            }
        }
    }
}

fn brand(ui: &mut Ui) {
    let p = palette(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(vec2(30.0, 30.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(8), p.accent);
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, Icon::PenLine.unicode(), widgets::icon_font(17.0), p.on_accent);
}

pub struct Title<'a> {
    pub name: &'a str,
    pub dirty: bool,
}

pub fn show(
    ui: &mut Ui,
    title: Title<'_>,
    current: &Current,
    lang: Lang,
    sidebar: Option<bool>,
    switches: &menus::Switches,
) -> Vec<Action> {
    let mut out = Vec::new();
    let p = palette(ui.ctx());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        brand(ui);
        ui.add_space(6.0);
        let narrow = ui.available_width() < 860.0;
        let file = widgets::dropdown(ui, lang.pick("Fichier", "File"), 92.0, lang.pick("Menu Fichier", "File menu"));
        Popup::menu(&file).show(|ui| file_menu(ui, lang, &mut out));
        let insert = widgets::dropdown(ui, lang.pick("Insérer", "Insert"), 92.0, lang.pick("Menu Insérer", "Insert menu"));
        Popup::menu(&insert).show(|ui| menus::insert(ui, lang, &mut out));
        let review = widgets::dropdown(ui, lang.pick("Révision", "Review"), 98.0, lang.pick("Menu Révision", "Review menu"));
        Popup::menu(&review).show(|ui| menus::review(ui, current, switches, lang, &mut out));
        widgets::divider(ui);
        if !narrow {
            for (icon, name, action) in
                [(Icon::FilePlus, lang.pick("Nouveau", "New"), Action::New), (Icon::FolderOpen, lang.pick("Ouvrir", "Open"), Action::Open)]
            {
                if icon_button(ui, icon, name, false).clicked() {
                    out.push(action);
                }
            }
        }
        if icon_button(ui, Icon::Save, lang.pick("Enregistrer (Ctrl+S)", "Save (Ctrl+S)"), false).clicked() {
            out.push(Action::Save);
        }
        for (icon, name, enabled, action) in [
            (Icon::Undo2, lang.pick("Annuler (Ctrl+Z)", "Undo (Ctrl+Z)"), current.can_undo, Action::Undo),
            (Icon::Redo2, lang.pick("Rétablir (Ctrl+Y)", "Redo (Ctrl+Y)"), current.can_redo, Action::Redo),
        ] {
            if ui.add_enabled_ui(enabled, |ui| icon_button(ui, icon, name, false)).inner.clicked() {
                out.push(action);
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let name = if sidebar.is_some() {
                lang.pick("Volet latéral", "Side panel")
            } else {
                lang.pick("Fenêtre trop étroite pour le volet", "Window too narrow for the side panel")
            };
            let panel = ui.add_enabled_ui(sidebar.is_some(), |ui| icon_button(ui, Icon::PanelRight, name, sidebar == Some(true)));
            if panel.inner.clicked() {
                out.push(Action::ToggleSidebar);
            }
            let dark = ui.ctx().theme() == egui::Theme::Dark;
            let (icon, name) = if dark {
                (Icon::Sun, lang.pick("Thème clair", "Light theme"))
            } else {
                (Icon::Moon, lang.pick("Thème sombre", "Dark theme"))
            };
            if icon_button(ui, icon, name, false).clicked() {
                out.push(Action::ToggleTheme);
            }
            let other = if lang == Lang::Fr { Lang::En } else { Lang::Fr };
            let response = icon_button(ui, Icon::Languages, lang.pick("Interface in English", "Interface en français"), false);
            if response.clicked() {
                out.push(Action::Language(other));
            }
            if icon_button(ui, Icon::Search, lang.pick("Rechercher et remplacer (Ctrl+F)", "Find and replace (Ctrl+F)"), false).clicked() {
                out.push(Action::Find);
            }
            // The name takes what is left, in the middle.
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add_space(12.0);
                let name = RichText::new(title.name).font(FontId::new(16.0, theme::bold()));
                ui.add(egui::Label::new(name).truncate());
                if title.dirty && ui.available_width() > 90.0 {
                    ui.label(RichText::new(lang.pick("• modifié", "• edited")).size(13.0).color(p.muted));
                }
            });
        });
    });
    out
}
