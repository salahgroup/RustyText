//! The controls of RustyText, drawn by hand so that they look the same everywhere.

use crate::theme::{self, palette};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2,
};
use lucide_icons::Icon;

pub fn icon_font(size: f32) -> FontId {
    FontId::new(size, theme::icons())
}

/// Rounded highlight that fades in under a hovered or selected control.
fn backdrop(ui: &Ui, response: &Response, selected: bool, radius: u8) {
    let p = palette(ui.ctx());
    let hover = ui.ctx().animate_bool(response.id, response.hovered() && ui.is_enabled());
    let fill = if selected { p.accent_soft } else { p.hover.gamma_multiply(hover) };
    let fill = if response.is_pointer_button_down_on() { p.accent_soft } else { fill };
    ui.painter().rect_filled(response.rect, CornerRadius::same(radius), fill);
    if response.has_focus() {
        ui.painter().rect_stroke(response.rect, CornerRadius::same(radius), Stroke::new(1.5, p.accent), StrokeKind::Inside);
    }
}

fn foreground(ui: &Ui, selected: bool) -> Color32 {
    let p = palette(ui.ctx());
    let color = if selected { p.accent } else { p.text };
    if ui.is_enabled() { color } else { p.muted.gamma_multiply(0.5) }
}

fn named(response: &Response, kind: Role, enabled: bool, name: &str) {
    response.widget_info(|| WidgetInfo::labeled(kind, enabled, name));
}

/// Square button showing an icon; `name` is its tooltip and its accessible name.
pub fn icon_button(ui: &mut Ui, icon: Icon, name: &str, selected: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
    named(&response, Role::Button, ui.is_enabled(), name);
    backdrop(ui, &response, selected, 7);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, icon.unicode(), icon_font(17.0), foreground(ui, selected));
    response.on_hover_text(name).on_disabled_hover_text(name)
}

/// Field-like button with a value and a chevron, for drop-down lists.
pub fn dropdown(ui: &mut Ui, value: &str, width: f32, name: &str) -> Response {
    let p = palette(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
    named(&response, Role::ComboBox, ui.is_enabled(), name);
    let border = if response.hovered() { p.accent.gamma_multiply(0.6) } else { p.border };
    ui.painter().rect(rect, CornerRadius::same(7), p.surface, Stroke::new(1.0, border), StrokeKind::Inside);
    let clip = Rect::from_min_max(rect.min, pos2(rect.right() - 22.0, rect.bottom()));
    let color = foreground(ui, false);
    ui.painter().with_clip_rect(clip).text(
        pos2(rect.left() + 9.0, rect.center().y),
        Align2::LEFT_CENTER,
        value,
        FontId::proportional(14.5),
        color,
    );
    ui.painter().text(
        pos2(rect.right() - 12.0, rect.center().y),
        Align2::CENTER_CENTER,
        Icon::ChevronDown.unicode(),
        icon_font(13.0),
        p.muted,
    );
    response.on_hover_text(name)
}

/// One line of a menu: icon, label, shortcut.
pub fn menu_item(ui: &mut Ui, icon: Option<Icon>, label: &str, shortcut: &str, selected: bool) -> Response {
    let p = palette(ui.ctx());
    let galley = ui.painter().layout_no_wrap(label.to_owned(), FontId::proportional(15.0), foreground(ui, selected));
    let width = (galley.size().x + 110.0).max(ui.available_width()).max(180.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
    named(&response, Role::Button, ui.is_enabled(), label);
    backdrop(ui, &response, selected, 6);
    if let Some(icon) = icon {
        ui.painter().text(
            pos2(rect.left() + 17.0, rect.center().y),
            Align2::CENTER_CENTER,
            icon.unicode(),
            icon_font(15.0),
            foreground(ui, selected),
        );
    }
    ui.painter().galley(pos2(rect.left() + 34.0, rect.center().y - galley.size().y / 2.0), galley, p.text);
    ui.painter().text(pos2(rect.right() - 10.0, rect.center().y), Align2::RIGHT_CENTER, shortcut, FontId::proportional(13.0), p.muted);
    if response.clicked() {
        ui.close();
    }
    response
}

/// Thin vertical rule between two groups of buttons.
pub fn divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(9.0, 30.0), Sense::hover());
    let color = palette(ui.ctx()).border;
    ui.painter().vline(rect.center().x, rect.y_range().shrink(5.0), Stroke::new(1.0, color));
}

fn button(ui: &mut Ui, label: &str, fill: Color32, text: Color32, line: Color32) -> Response {
    let galley = ui.painter().layout_no_wrap(label.to_owned(), FontId::new(15.0, theme::bold()), text);
    let (rect, response) = ui.allocate_exact_size(vec2((galley.size().x + 32.0).max(90.0), 34.0), Sense::click());
    named(&response, Role::Button, ui.is_enabled(), label);
    let lift = ui.ctx().animate_bool(response.id, response.hovered() || response.has_focus());
    let p = palette(ui.ctx());
    let fade = if ui.is_enabled() { 1.0 } else { 0.45 };
    ui.painter().rect(rect, CornerRadius::same(8), fill.gamma_multiply(fade), Stroke::new(1.0, line), StrokeKind::Inside);
    ui.painter().rect_filled(rect, CornerRadius::same(8), p.text.gamma_multiply(0.08 * lift));
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, text);
    response
}

/// The main action of a dialog.
pub fn primary(ui: &mut Ui, label: &str) -> Response {
    let p = palette(ui.ctx());
    button(ui, label, p.accent, p.on_accent, p.accent)
}

pub fn secondary(ui: &mut Ui, label: &str) -> Response {
    let p = palette(ui.ctx());
    button(ui, label, p.surface, p.text, p.border)
}

/// Small grey title above a group of controls.
pub fn caption(ui: &mut Ui, label: &str) {
    let p = palette(ui.ctx());
    ui.add_space(10.0);
    ui.label(egui::RichText::new(label.to_uppercase()).font(FontId::new(12.0, theme::bold())).color(p.muted));
    ui.add_space(2.0);
}

const SWATCHES: [u32; 30] = [
    0x000000, 0x434343, 0x666666, 0x999999, 0xcccccc, 0xffffff, 0xc00000, 0xe06666, 0xf6b26b, 0xffd966, 0x93c47d, 0x76a5af, 0x6fa8dc,
    0x8e7cc3, 0xc27ba0, 0x990000, 0xe69138, 0xf1c232, 0x38761d, 0x134f5c, 0x1f4e79, 0x0b5394, 0x351c75, 0x741b47, 0xffff00, 0x00ff00,
    0x00ffff, 0xff9ecb, 0xfff2a8, 0xd9ead3,
];

/// Grid of colours; `Some(None)` is the "none" choice.
pub fn color_grid(ui: &mut Ui, none: &str) -> Option<Option<rt_core::Color>> {
    let mut picked = None;
    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
    ui.set_width(6.0 * 26.0 + 5.0 * 4.0);
    if menu_item(ui, Some(Icon::Ban), none, "", false).clicked() {
        picked = Some(None);
    }
    for row in SWATCHES.chunks(6) {
        ui.horizontal(|ui| {
            for &v in row {
                let color = rt_core::Color::rgb((v >> 16) as u8, (v >> 8) as u8, v as u8);
                let (rect, response) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                named(&response, Role::Button, true, &format!("#{}", color.to_hex()));
                let grow = ui.ctx().animate_bool(response.id, response.hovered());
                let fill = Color32::from_rgb(color.r, color.g, color.b);
                let line = Stroke::new(1.0 + grow, if grow > 0.0 { palette(ui.ctx()).accent } else { palette(ui.ctx()).border });
                ui.painter().rect(rect.shrink(2.0 - 2.0 * grow), CornerRadius::same(6), fill, line, StrokeKind::Inside);
                if response.clicked() {
                    picked = Some(Some(color));
                    ui.close();
                }
            }
        });
    }
    picked
}

/// Grid to choose the size of a new table; returns rows and columns on click.
pub fn table_grid(ui: &mut Ui, label: impl Fn(usize, usize) -> String) -> Option<(usize, usize)> {
    const ROWS: usize = 8;
    const COLUMNS: usize = 10;
    let p = palette(ui.ctx());
    let cell = 22.0;
    let (area, response) = ui.allocate_exact_size(vec2(cell * COLUMNS as f32, cell * ROWS as f32), Sense::click());
    named(&response, Role::Button, true, "table grid");
    let over = response.hover_pos().map(|at| {
        let at = (at - area.min) / cell;
        ((at.y as usize + 1).min(ROWS), (at.x as usize + 1).min(COLUMNS))
    });
    for r in 0..ROWS {
        for c in 0..COLUMNS {
            let rect = Rect::from_min_size(area.min + vec2(c as f32 * cell, r as f32 * cell), vec2(cell, cell)).shrink(2.0);
            let on = over.is_some_and(|(rows, columns)| r < rows && c < columns);
            let (fill, line) = if on { (p.accent_soft, p.accent) } else { (p.surface, p.border) };
            ui.painter().rect(rect, CornerRadius::same(3), fill, Stroke::new(1.0, line), StrokeKind::Inside);
        }
    }
    let (rows, columns) = over.unwrap_or((0, 0));
    ui.vertical_centered(|ui| ui.label(label(rows, columns)));
    let picked = over.filter(|_| response.clicked());
    if picked.is_some() {
        ui.close();
    }
    picked
}
