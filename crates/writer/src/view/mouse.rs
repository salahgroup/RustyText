//! Clicks and drags: text selection, going into headers and notes, and what a drag is moving.

use super::{Canvas, Sheet, canvas_id, link_at, objects, tables, zones};
use crate::action::Action;
use crate::i18n::Lang;
use crate::session::Session;
use eframe::egui::{self, CursorIcon, PointerButton, Pos2, Response, Sense, Ui, vec2};
use rt_core::{Length, NodeId};
use rt_document::{Position, Range, Story};
use rt_editor::Command;
use rt_layout::Layout;

/// Screen distance within which a column border is caught.
const CATCH: f32 = 4.0;

#[derive(Clone, PartialEq, Debug)]
pub(super) enum Drag {
    Text,
    /// A corner or side of a picture: which way it pulls, and where it started.
    Resize {
        id: NodeId,
        pull: (i8, i8),
        from: Pos2,
    },
    Move {
        id: NodeId,
        from: Pos2,
    },
    Column(Border),
}

/// The right edge of a cell, which widens or narrows its column.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct Border {
    pub at: Position,
    pub column: usize,
    pub from: f32,
    pub page: usize,
}

/// The column border under the pointer.
fn border_at(session: &Session, layout: &Layout, sheet: &Sheet, at: Pos2) -> Option<Border> {
    let (page, _) = sheet.locate(at)?;
    tables::areas(layout, page).into_iter().find_map(|(story, mut path, row, cell, area)| {
        let rect = sheet.place(page, area)?;
        let near = (at.x - rect.right()).abs() <= CATCH && at.y >= rect.top() && at.y < rect.bottom();
        if !near || story != session.range().head.story {
            return None;
        }
        let table = tables::table_at(session.doc(), story, &path)?;
        let (column, span) = tables::columns_of(table, row, cell);
        path.extend([rt_document::Step::Cell { row, cell }, rt_document::Step::Block(0)]);
        Some(Border { at: Position { story, path, offset: 0 }, column: column + span - 1, from: at.x, page })
    })
}

impl Canvas {
    fn text_at(&self, session: &Session, layout: &Layout, sheet: &Sheet, at: Pos2) -> Option<(usize, Position)> {
        let (page, point) = sheet.locate(at)?;
        let story = session.range().head.story;
        Some((page, layout.hit_in(page, point, zones::accepts(story))?))
    }

    /// Goes into the header, footer, note or frame under the pointer, or back to the body.
    fn change_story(&mut self, session: &mut Session, layout: &Layout, sheet: &Sheet, at: Pos2, double: bool) -> bool {
        let Some((page, point)) = sheet.locate(at) else { return false };
        let zone = zones::zone_at(layout, page, point);
        let story = session.range().head.story;
        if zones::holds(story, zone) {
            return false;
        }
        let target = match zone {
            // Margins take a double click; a note or a frame a single one.
            zones::Zone::Header | zones::Zone::Footer if double => {
                self.current_page = page;
                return zones::edit_margin(session, layout, page, zone == zones::Zone::Footer);
            }
            zones::Zone::Inside(inside) => Some(inside),
            zones::Zone::Body if double || !matches!(story, Story::Header { .. } | Story::Footer { .. }) => Some(Story::Body),
            _ => None,
        };
        let Some(target) = target else { return false };
        match layout.hit_in(page, point, |s| s == target) {
            Some(position) => {
                self.current_page = page;
                session.caret_at(position);
                true
            }
            None => false,
        }
    }

    fn press(&mut self, ui: &Ui, session: &mut Session, layout: &Layout, sheet: &Sheet, at: Pos2) {
        let shift = ui.input(|i| i.modifiers.shift);
        if let Some((id, pull)) = self.handle_at(layout, sheet, at) {
            self.drag = Some(Drag::Resize { id, pull, from: at });
            return;
        }
        if let Some(id) = objects::drawing_at(session, layout, sheet, at) {
            self.object = Some(id);
            self.drag = Some(Drag::Move { id, from: at });
            objects::select_host(session, id);
            return;
        }
        self.object = None;
        if let Some(border) = border_at(session, layout, sheet, at) {
            self.drag = Some(Drag::Column(border));
            return;
        }
        if self.change_story(session, layout, sheet, at, false) {
            return;
        }
        let outside =
            sheet.locate(at).is_some_and(|(page, point)| !zones::holds(session.range().head.story, zones::zone_at(layout, page, point)));
        if outside {
            return;
        }
        let Some((page, position)) = self.text_at(session, layout, sheet, at) else { return };
        self.current_page = page;
        if ui.input(|i| i.modifiers.command)
            && let Some(url) = link_at(session, &position)
        {
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        }
        let anchor = if shift { session.range().anchor.clone() } else { position.clone() };
        session.select(Range { anchor, head: position });
        self.drag = Some(Drag::Text);
    }

    fn dragging(&mut self, ui: &mut Ui, session: &mut Session, layout: &Layout, sheet: &Sheet, at: Pos2) {
        match &self.drag {
            Some(Drag::Text) => {
                if let Some((_, head)) = self.text_at(session, layout, sheet, at) {
                    let anchor = session.range().anchor.clone();
                    session.select(Range { anchor, head });
                }
                // Scrolls when the pointer is near or past an edge while selecting.
                let area = sheet.area;
                let over = (at.y - (area.bottom() - 24.0)).max(0.0) - (area.top() + 24.0 - at.y).max(0.0);
                if over != 0.0 {
                    ui.scroll_with_delta(vec2(0.0, -over.clamp(-60.0, 60.0) * 0.5));
                    ui.ctx().request_repaint();
                }
            }
            Some(Drag::Column(border)) => {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeColumn);
                if let Some(page) = sheet.pages.get(border.page) {
                    let line = eframe::egui::Stroke::new(1.0, crate::theme::palette(ui.ctx()).accent);
                    ui.painter().vline(at.x, page.y_range(), line);
                }
            }
            Some(Drag::Resize { id, pull, from }) => self.paint_resize(ui, layout, sheet, (*id, *pull), at - *from),
            Some(Drag::Move { .. }) => ui.ctx().set_cursor_icon(CursorIcon::Grabbing),
            None => {}
        }
    }

    fn release(&mut self, session: &mut Session, layout: &Layout, sheet: &Sheet, at: Pos2) {
        match self.drag.take() {
            Some(Drag::Column(border)) => {
                let moved = Length::pt(f64::from((at.x - border.from) / sheet.k));
                let table = border.at.path.split_last().and_then(|(_, p)| p.split_last()).map(|(_, p)| p.to_vec());
                let width = table
                    .and_then(|p| tables::table_at(session.doc(), border.at.story, &p))
                    .and_then(|t| t.grid.get(border.column).copied());
                if let Some(width) = width.filter(|_| moved.abs() > Length::pt(1.0)) {
                    session.caret_at(border.at);
                    session.run(Command::ColumnWidth { column: border.column, width: (width + moved).max(Length::mm(5.0)) });
                }
            }
            Some(Drag::Resize { id, pull, from }) => objects::resize(session, layout, id, pull, (at - from) / sheet.k),
            Some(Drag::Move { id, from }) if (at - from).length() > 4.0 => {
                objects::move_to(session, layout, sheet, id, from, at);
            }
            _ => {}
        }
    }

    fn hover(&self, ui: &Ui, session: &Session, layout: &Layout, sheet: &Sheet, at: Pos2) {
        let icon = if let Some((_, pull)) = self.handle_at(layout, sheet, at) {
            objects::cursor(pull)
        } else if objects::drawing_at(session, layout, sheet, at).is_some() {
            CursorIcon::Grab
        } else if border_at(session, layout, sheet, at).is_some() {
            CursorIcon::ResizeColumn
        } else if sheet.pages.iter().any(|p| p.contains(at)) {
            CursorIcon::Text
        } else {
            return;
        };
        ui.ctx().set_cursor_icon(icon);
    }

    pub(super) fn mouse(&mut self, ui: &mut Ui, session: &mut Session, layout: &Layout, sheet: &Sheet, lang: Lang) -> Vec<Action> {
        let response: Response = ui.interact(sheet.area, canvas_id(), Sense::click_and_drag());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Unknown, true, "document"));
        if self.blocked {
            ui.memory_mut(|m| m.surrender_focus(canvas_id()));
            return Vec::new();
        }
        if ui.memory(|m| m.focused().is_none()) || response.is_pointer_button_down_on() {
            response.request_focus();
        }
        let filter = egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true };
        ui.memory_mut(|m| m.set_focus_lock_filter(canvas_id(), filter));
        if let Some(at) = response.hover_pos().filter(|_| self.drag.is_none()) {
            self.hover(ui, session, layout, sheet, at);
        }
        let (pressed, released, secondary, at) = ui.input(|i| {
            let primary = PointerButton::Primary;
            (i.pointer.button_pressed(primary), i.pointer.button_released(primary), i.pointer.secondary_pressed(), i.pointer.interact_pos())
        });
        if let Some(at) = at {
            let on_document = response.contains_pointer();
            if secondary && on_document {
                self.open_context(session, layout, sheet, at);
            } else if pressed && on_document {
                self.press(ui, session, layout, sheet, at);
                self.goal = None;
                self.restart_blink(ui.ctx());
            } else if released {
                self.release(session, layout, sheet, at);
            } else if self.drag.is_some() && ui.input(|i| i.pointer.primary_down()) {
                self.dragging(ui, session, layout, sheet, at);
            }
            if response.triple_clicked() || response.double_clicked() {
                self.multiple_click(session, layout, sheet, at, response.triple_clicked());
            }
        }
        self.context_menu(&response, session, lang)
    }

    fn multiple_click(&mut self, session: &mut Session, layout: &Layout, sheet: &Sheet, at: Pos2, triple: bool) {
        if self.object.is_some() {
            return;
        }
        if !triple && self.change_story(session, layout, sheet, at, true) {
            return;
        }
        let Some((_, position)) = self.text_at(session, layout, sheet, at) else { return };
        if triple {
            session.select_paragraph(&position);
        } else {
            session.select_word(&position);
        }
        self.drag = None;
    }
}
