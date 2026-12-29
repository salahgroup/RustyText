//! Horizontal ruler: margins, the indents of the current paragraph and its tab stops.

use crate::i18n::Lang;
use crate::theme::palette;
use eframe::egui::{Align2, Color32, FontId, Id, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};
use rt_core::Length;
use rt_document::{PageSetup, ParaFormat, ParaProps, TabAlign, TabLeader, TabStop};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Handle {
    First,
    Left,
    Right,
    Tab(usize),
}

/// Rounds to the nearest eighth of a centimetre.
fn snap(length: Length) -> Length {
    Length::cm((length.to_cm() * 8.0).round() / 8.0)
}

/// Returns the paragraph properties to apply after a drag or a click.
pub fn show(ui: &mut Ui, setup: &PageSetup, para: &ParaFormat, page: (f32, f32), lang: Lang) -> Option<ParaProps> {
    let p = palette(ui.ctx());
    let (area, response) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    let (left, width) = page;
    let painter = ui.painter_at(area);
    let per_emu = width / setup.size.width.0.max(1) as f32;
    let x = |l: Length| left + l.0 as f32 * per_emu;
    let text_left = setup.margins.left + setup.gutter;
    let text_right = setup.size.width - setup.margins.right;
    let band = Rect::from_min_max(pos2(x(Length::ZERO), area.top() + 5.0), pos2(x(setup.size.width), area.bottom() - 5.0));
    painter.rect_filled(band, 3.0, p.hover);
    painter.rect_filled(Rect::from_x_y_ranges(x(text_left)..=x(text_right), band.y_range()), 0.0, p.surface);
    let step = if per_emu * (Length::PER_CM as f32) < 24.0 { 2 } else { 1 };
    let centimetres = setup.size.width.to_cm().floor().clamp(0.0, 200.0) as i32;
    // Margins come from the file: the loop must stay short whatever they say.
    let first = text_left.to_cm().floor().clamp(0.0, 200.0) as i32;
    for i in -first * 4..=(centimetres - first) * 4 {
        let at = x(text_left + Length::cm(f64::from(i) / 4.0));
        if at < band.left() || at > band.right() {
            continue;
        }
        if i % 4 == 0 && (i / 4) % step == 0 && i != 0 {
            painter.text(pos2(at, band.center().y), Align2::CENTER_CENTER, (i / 4).abs(), FontId::proportional(10.5), p.muted);
        } else if i % 2 == 0 && i % 4 != 0 {
            painter.vline(at, band.center().y - 2.0..=band.center().y + 2.0, Stroke::new(1.0, p.border));
        }
    }

    let start = text_left + para.indent_start;
    let end = text_right - para.indent_end;
    let mut handles = vec![
        (Handle::First, x(start + para.indent_first), area.top() + 6.0, lang.pick("Retrait de première ligne", "First line indent")),
        (Handle::Left, x(start), area.bottom() - 6.0, lang.pick("Retrait à gauche", "Left indent")),
        (Handle::Right, x(end), area.bottom() - 6.0, lang.pick("Retrait à droite", "Right indent")),
    ];
    let tab_name = lang.pick("Tabulation : glisser hors de la règle pour la retirer", "Tab stop: drag off the ruler to remove");
    handles.extend(para.tabs.iter().enumerate().map(|(i, t)| (Handle::Tab(i), x(text_left + t.position), area.bottom() - 6.0, tab_name)));

    let dragging = Id::unique("ruler-drag");
    let mut change = None;
    let mut over_handle = false;
    for (handle, at, y, name) in handles {
        let hit = Rect::from_center_size(pos2(at, y), vec2(11.0, 11.0));
        let id = match handle {
            Handle::Tab(i) => dragging.with(i + 3),
            Handle::First => dragging.with(0),
            Handle::Left => dragging.with(1),
            Handle::Right => dragging.with(2),
        };
        let grab = ui.interact(hit, id, Sense::drag()).on_hover_text(name);
        over_handle |= grab.hovered();
        let pointer = grab.interact_pointer_pos().filter(|_| grab.dragged() || grab.drag_stopped());
        let shown = pointer.map_or(at, |p| p.x.clamp(band.left(), band.right()));
        let color = if grab.hovered() || grab.dragged() { p.accent } else { p.muted };
        match handle {
            Handle::Tab(_) => {
                painter.add(Shape::line(
                    vec![pos2(shown, y - 5.0), pos2(shown, y + 2.0), pos2(shown + 5.0, y + 2.0)],
                    Stroke::new(1.8, color),
                ));
            }
            _ => {
                let tip = if handle == Handle::First { 6.0 } else { -6.0 };
                let points = vec![pos2(shown - 5.0, y - tip / 2.0), pos2(shown + 5.0, y - tip / 2.0), pos2(shown, y + tip / 2.0)];
                painter.add(Shape::convex_polygon(points, color, Stroke::new(1.0, Color32::TRANSPARENT)));
            }
        }
        let (Some(pointer), true) = (pointer, grab.drag_stopped()) else { continue };
        let here = snap(Length(((pointer.x - left) / per_emu) as i64) - text_left);
        let room = text_right - text_left - Length::cm(1.0);
        change = Some(match handle {
            Handle::Left => ParaProps { indent_start: Some(here.min(room)), ..Default::default() },
            Handle::First => ParaProps { indent_first: Some(here.min(room) - para.indent_start), ..Default::default() },
            Handle::Right => {
                let from_right = text_right - text_left - here;
                ParaProps { indent_end: Some(from_right.min(room).max(Length::ZERO)), ..Default::default() }
            }
            Handle::Tab(i) => {
                let mut tabs = Vec::new();
                if let Some(old) = para.tabs.get(i) {
                    tabs.push(TabStop { align: TabAlign::Clear, ..*old });
                    if area.expand2(vec2(0.0, 18.0)).contains(pointer) {
                        tabs.push(TabStop { position: here.max(Length::ZERO), ..*old });
                    }
                }
                ParaProps { tabs: Some(tabs), ..Default::default() }
            }
        });
    }
    if let Some(pointer) = response.interact_pointer_pos().filter(|_| response.clicked() && !over_handle) {
        let here = snap(Length(((pointer.x - left) / per_emu) as i64) - text_left);
        if here > Length::ZERO && here < text_right - text_left {
            let mut tabs = para.tabs.clone();
            tabs.push(TabStop { position: here, align: TabAlign::Start, leader: TabLeader::None });
            change = Some(ParaProps { tabs: Some(tabs), ..Default::default() });
        }
    }
    change
}
