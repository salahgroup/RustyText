//! Pictures and frames picked with the mouse: handles, resizing and moving.

use super::{Canvas, Sheet, zones};
use crate::session::Session;
use crate::theme::palette;
use eframe::egui::{Color32, CursorIcon, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2, vec2};
use rt_core::{Length, NodeId};
use rt_document::{
    Anchor, Drawing, DrawingKind, HorizontalAlign, HorizontalFrom, Inline, OBJECT, Position, Range, VerticalAlign, VerticalFrom,
};
use rt_editor::Command;
use rt_layout::Layout;
use std::sync::Arc;

const HANDLE: f32 = 8.0;
/// The eight handles, by the sides each one pulls.
const HANDLES: [(i8, i8); 8] = [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)];

fn found(layout: &Layout, sheet: &Sheet, id: NodeId) -> Option<(Rect, Arc<Drawing>)> {
    sheet.shown().find_map(|page| {
        let (area, drawing) = layout.drawings(page).into_iter().find(|d| d.1.id == id)?;
        Some((sheet.place(page, area)?, drawing))
    })
}

/// The picture under a point; a frame is caught by its edge only, its inside being text.
pub(super) fn drawing_at(session: &Session, layout: &Layout, sheet: &Sheet, at: Pos2) -> Option<NodeId> {
    let (page, _) = sheet.locate(at)?;
    let story = session.range().head.story;
    layout.drawings(page).into_iter().rev().find_map(|(area, drawing)| {
        let rect = sheet.place(page, area)?;
        let framed = matches!(&drawing.kind, DrawingKind::TextFrame { .. })
            || matches!(&drawing.kind, DrawingKind::Shape(s) if !s.blocks.is_empty());
        let caught = rect.contains(at) && !(framed && rect.shrink(6.0).contains(at));
        (caught && host(session, drawing.id).is_some_and(|p| zones::accepts(story)(p.story))).then_some(drawing.id)
    })
}

/// Where the drawing sits in the text: the position before its object character.
pub fn host(session: &Session, id: NodeId) -> Option<Position> {
    let doc = session.doc();
    let story = session.range().head.story;
    let holds = |p: &rt_document::Paragraph| {
        let index = p.inlines.iter().position(|i| matches!(i, Inline::Drawing(d) if d.id == id))?;
        p.text.match_indices(OBJECT).nth(index).map(|(offset, _)| offset)
    };
    if story == rt_document::Story::Body {
        return crate::text::paragraphs(doc).into_iter().find_map(|(path, p)| Some(crate::text::at(&path, holds(p)?)));
    }
    // Headers and notes are short: walk their top paragraphs.
    let caret = &session.range().head;
    (0..10_000)
        .map(|i| Position { story, path: vec![rt_document::Step::Block(i)], offset: 0 })
        .take_while(|at| doc.paragraph(at).is_some() || at.path <= caret.path)
        .find_map(|at| Some(Position { offset: holds(doc.paragraph(&at)?)?, ..at }))
}

/// Selects the object character, so that copy, cut and delete act on the picture.
pub(super) fn select_host(session: &mut Session, id: NodeId) {
    if let Some(at) = host(session, id) {
        let head = Position { offset: at.offset + OBJECT.len_utf8(), ..at.clone() };
        session.select(Range { anchor: at, head });
    }
}

pub(super) fn cursor(pull: (i8, i8)) -> CursorIcon {
    match pull {
        (0, _) => CursorIcon::ResizeVertical,
        (_, 0) => CursorIcon::ResizeHorizontal,
        (x, y) if x == y => CursorIcon::ResizeNwSe,
        _ => CursorIcon::ResizeNeSw,
    }
}

fn handle_centre(rect: Rect, pull: (i8, i8)) -> Pos2 {
    rect.center() + vec2(f32::from(pull.0) * rect.width() / 2.0, f32::from(pull.1) * rect.height() / 2.0)
}

/// Size after a handle moved by `by`; corners keep the proportions.
fn resized(size: Vec2, pull: (i8, i8), by: Vec2) -> Vec2 {
    let grown = vec2(size.x + by.x * f32::from(pull.0), size.y + by.y * f32::from(pull.1));
    let new = if pull.0 != 0 && pull.1 != 0 {
        let k = (grown.x / size.x.max(1.0)).max(grown.y / size.y.max(1.0));
        size * k
    } else {
        grown
    };
    new.max(vec2(8.0, 8.0))
}

pub(super) fn resize(session: &mut Session, layout: &Layout, id: NodeId, pull: (i8, i8), by_points: Vec2) {
    let Some(drawing) = (0..layout.pages.len()).find_map(|p| layout.drawings(p).into_iter().find(|d| d.1.id == id)) else { return };
    let mut new = (*drawing.1).clone();
    let size = vec2(new.size.width.to_pt() as f32, new.size.height.to_pt() as f32);
    let to = resized(size, pull, by_points);
    new.size.width = Length::pt(f64::from(to.x));
    new.size.height = Length::pt(f64::from(to.y));
    if new.size != drawing.1.size {
        session.run(Command::ChangeDrawing(Box::new(new)));
        select_host(session, id);
    }
}

/// Moves a picture in the line to the place in the text under the pointer, and a floating one by the same distance.
pub(super) fn move_to(session: &mut Session, layout: &Layout, sheet: &Sheet, id: NodeId, from: Pos2, to: Pos2) {
    let Some((rect, drawing)) = found(layout, sheet, id) else { return };
    let mut new = (*drawing).clone();
    if let Anchor::Floating { horizontal, vertical, .. } = &mut new.anchor {
        let Some(page) = sheet.locate(rect.center()).and_then(|(p, _)| sheet.pages.get(p)) else { return };
        let target = (rect.min + (to - from) - page.min) / sheet.k;
        let by = (to - from) / sheet.k;
        let shift = |o: Length, v: f32| o + Length::pt(f64::from(v));
        *horizontal = match horizontal.1 {
            HorizontalAlign::Offset(o) => (horizontal.0, HorizontalAlign::Offset(shift(o, by.x))),
            _ => (HorizontalFrom::Page, HorizontalAlign::Offset(shift(Length::ZERO, target.x))),
        };
        *vertical = match vertical.1 {
            VerticalAlign::Offset(o) => (vertical.0, VerticalAlign::Offset(shift(o, by.y))),
            _ => (VerticalFrom::Page, VerticalAlign::Offset(shift(Length::ZERO, target.y))),
        };
        session.run(Command::ChangeDrawing(Box::new(new)));
        return;
    }
    let story = session.range().head.story;
    let Some((page, point)) = sheet.locate(to) else { return };
    let Some(target) = layout.hit_in(page, point, zones::accepts(story)) else { return };
    select_host(session, id);
    session.run(Command::MoveSelection { to: target, copy: false });
}

impl Canvas {
    pub(super) fn handle_at(&self, layout: &Layout, sheet: &Sheet, at: Pos2) -> Option<(NodeId, (i8, i8))> {
        let id = self.object?;
        let (rect, _) = found(layout, sheet, id)?;
        HANDLES.into_iter().find(|&p| handle_centre(rect, p).distance(at) <= HANDLE).map(|p| (id, p))
    }

    pub(super) fn paint_object(&self, ui: &Ui, layout: &Layout, sheet: &Sheet) {
        let Some((rect, _)) = self.object.and_then(|id| found(layout, sheet, id)) else { return };
        let accent = palette(ui.ctx()).accent;
        ui.painter().rect_stroke(rect, 0, Stroke::new(1.5, accent), StrokeKind::Outside);
        for pull in HANDLES {
            let square = Rect::from_center_size(handle_centre(rect, pull), Vec2::splat(HANDLE));
            ui.painter().rect(square, 2, Color32::WHITE, Stroke::new(1.5, accent), StrokeKind::Middle);
        }
    }

    pub(super) fn paint_resize(&self, ui: &Ui, layout: &Layout, sheet: &Sheet, (id, pull): (NodeId, (i8, i8)), by: Vec2) {
        let Some((rect, _)) = found(layout, sheet, id) else { return };
        let size = resized(rect.size(), pull, by);
        let fixed = handle_centre(rect, (-pull.0, -pull.1));
        let centre = fixed + vec2(f32::from(pull.0) * size.x / 2.0, f32::from(pull.1) * size.y / 2.0);
        let preview = Rect::from_center_size(centre, size);
        ui.ctx().set_cursor_icon(cursor(pull));
        ui.painter().rect_stroke(preview, 0, Stroke::new(1.0, palette(ui.ctx()).accent), StrokeKind::Middle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_keep_the_proportions() {
        let size = vec2(100.0, 50.0);
        assert_eq!(resized(size, (1, 1), vec2(100.0, 0.0)), vec2(200.0, 100.0));
        assert_eq!(resized(size, (1, 0), vec2(20.0, 30.0)), vec2(120.0, 50.0));
        assert_eq!(resized(size, (-1, 0), vec2(500.0, 0.0)), vec2(8.0, 50.0));
    }
}
