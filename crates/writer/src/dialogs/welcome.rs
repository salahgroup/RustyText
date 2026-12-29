//! Start window: templates and recent documents.

use super::{Outcome, title};
use crate::action::Action;
use crate::i18n::Lang;
use crate::templates::{self, Template};
use crate::theme::palette;
use crate::widgets;
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use lucide_icons::Icon;
use std::path::PathBuf;

/// A little page that suggests what the template looks like.
fn thumbnail(painter: &egui::Painter, page: Rect, template: Template) {
    painter.rect_filled(page, 3.0, Color32::WHITE);
    let ink = Color32::from_gray(190);
    let accent = Color32::from_rgb(0x33, 0x55, 0xd1);
    let mut y = page.top() + 12.0;
    let mut bar = |x: f32, width: f32, height: f32, color: Color32, gap: f32| {
        painter.rect_filled(Rect::from_min_size(pos2(page.left() + x, y), vec2(width, height)), 1.0, color);
        y += height + gap;
    };
    let w = page.width() - 20.0;
    match template {
        Template::Blank => {
            painter.text(page.center(), Align2::CENTER_CENTER, Icon::Plus.unicode(), widgets::icon_font(28.0), accent);
        }
        Template::Letter => {
            for width in [0.4, 0.5] {
                bar(10.0, w * width, 3.0, ink, 3.0);
            }
            bar(10.0 + w * 0.55, w * 0.45, 3.0, ink, 12.0);
            for width in [0.35, 1.0, 1.0, 0.9, 1.0, 0.6] {
                bar(10.0, w * width, 3.0, ink, 4.5);
            }
        }
        Template::Report | Template::Minutes => {
            bar(10.0, w * 0.7, 6.0, Color32::from_gray(60), 4.0);
            bar(10.0, w * 0.5, 3.0, ink, 9.0);
            bar(10.0, w * 0.4, 4.0, accent, 5.0);
            for width in [1.0, 1.0, 0.8] {
                bar(10.0, w * width, 3.0, ink, 4.0);
            }
            let top = y + 6.0;
            for row in 0..3 {
                let cell = Rect::from_min_size(pos2(page.left() + 10.0, top + row as f32 * 8.0), vec2(w, 8.0));
                painter.rect_stroke(cell, 0.0, Stroke::new(1.0, ink), StrokeKind::Inside);
                painter.vline(cell.center().x, cell.y_range(), Stroke::new(1.0, ink));
            }
        }
        Template::Resume => {
            bar(10.0, w * 0.6, 7.0, Color32::from_gray(60), 4.0);
            bar(10.0, w * 0.45, 3.0, ink, 9.0);
            for _ in 0..3 {
                bar(10.0, w * 0.35, 4.0, accent, 4.0);
                bar(10.0, w, 3.0, ink, 3.0);
                bar(10.0, w * 0.75, 3.0, ink, 8.0);
            }
        }
    }
}

fn card(ui: &mut Ui, template: Template, lang: Lang) -> bool {
    let p = palette(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(vec2(128.0, 178.0), Sense::click());
    let name = template.name(lang);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let hover = ui.ctx().animate_bool(response.id, response.hovered() || response.has_focus());
    let page = Rect::from_min_size(rect.min + vec2(12.0, 6.0 - 3.0 * hover), vec2(104.0, 138.0));
    let shadow = egui::Shadow { offset: [0, 3], blur: 10 + (8.0 * hover) as u8, spread: 0, color: p.shadow };
    ui.painter().add(shadow.as_shape(page, CornerRadius::same(3)));
    thumbnail(ui.painter(), page, template);
    let line = if hover > 0.0 { p.accent.gamma_multiply(hover) } else { p.border };
    ui.painter().rect_stroke(page, 3.0, Stroke::new(1.0 + hover, line), StrokeKind::Outside);
    let galley = ui.painter().layout(name.to_owned(), FontId::proportional(14.0), p.text, rect.width());
    ui.painter().galley(pos2(rect.center().x - galley.size().x / 2.0, rect.bottom() - 24.0), galley, p.text);
    response.clicked()
}

pub(super) fn show(ui: &mut Ui, lang: Lang, recent: &[PathBuf]) -> Outcome {
    let p = palette(ui.ctx());
    let mut outcome = Outcome::Keep;
    if title(ui, lang.pick("Bienvenue dans RustyText", "Welcome to RustyText"), lang) {
        outcome = Outcome::Cancel;
    }
    egui::ScrollArea::vertical().max_height(ui.ctx().content_rect().height() - 170.0).show(ui, |ui| {
        widgets::caption(ui, lang.pick("Créer", "Create"));
        ui.horizontal_wrapped(|ui| {
            for template in templates::ALL {
                if card(ui, template, lang) {
                    outcome = Outcome::Act(Action::Template(template));
                }
            }
        });
        widgets::caption(ui, lang.pick("Documents récents", "Recent documents"));
        if recent.is_empty() {
            let text = lang.pick("Les documents ouverts ou enregistrés apparaîtront ici.", "Documents you open or save will show up here.");
            ui.label(egui::RichText::new(text).color(p.muted));
        }
        for path in recent.iter().take(6) {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let folder = path.parent().map(|f| f.display().to_string()).unwrap_or_default();
            if widgets::menu_item(ui, Some(Icon::FileText), &name, &folder, false).clicked() {
                outcome = Outcome::Act(Action::OpenRecent(path.clone()));
            }
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if widgets::secondary(ui, lang.pick("Ouvrir un fichier…", "Open a file…")).clicked() {
                outcome = Outcome::Act(Action::Open);
            }
        });
    });
    outcome
}
