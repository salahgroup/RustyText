//! The flows of a page — body, header, footer, notes, frames — and going from one to another.

use super::Sheet;
use crate::i18n::Lang;
use crate::session::Session;
use crate::theme::palette;
use eframe::egui::{self, Align2, FontId, Stroke, Ui};
use rt_core::Point;
use rt_document::{Document, DrawingKind, HeaderVariant, Story};
use rt_editor::Command;
use rt_layout::Layout;

/// What is under the pointer.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Zone {
    Body,
    Header,
    Footer,
    /// A story of its own: a note or the text of a frame.
    Inside(Story),
}

pub fn zone_at(layout: &Layout, page: usize, at: Point) -> Zone {
    for (area, drawing) in layout.drawings(page).iter().rev() {
        let framed = match &drawing.kind {
            DrawingKind::TextFrame { .. } => true,
            DrawingKind::Shape(shape) => !shape.blocks.is_empty(),
            _ => false,
        };
        if framed && area.contains(at) {
            return Zone::Inside(Story::Frame(drawing.id));
        }
    }
    let note = layout.text_areas(page).into_iter().find(|a| {
        matches!(a.story, Story::Note(_)) && at.y >= a.lines.0 && at.y < a.lines.1 && a.area.origin.x <= at.x && at.x < a.area.right()
    });
    if let Some(note) = note {
        return Zone::Inside(note.story);
    }
    match layout.body_area(page) {
        Some((body, _)) if at.y < body.origin.y => Zone::Header,
        Some((body, _)) if at.y >= body.bottom() => Zone::Footer,
        _ => Zone::Body,
    }
}

/// Whether a click in `zone` stays in the story of the caret.
pub fn holds(story: Story, zone: Zone) -> bool {
    match (story, zone) {
        (Story::Body, Zone::Body) | (Story::Header { .. }, Zone::Header) | (Story::Footer { .. }, Zone::Footer) => true,
        (story, Zone::Inside(inside)) => story == inside,
        _ => false,
    }
}

/// The lines a click may land on while the caret is in `story`.
pub fn accepts(story: Story) -> impl Fn(Story) -> bool {
    move |other| match (story, other) {
        (Story::Header { .. }, Story::Header { .. }) | (Story::Footer { .. }, Story::Footer { .. }) => true,
        _ => story == other,
    }
}

/// Which header a page of a section shows.
fn variant(doc: &Document, layout: &Layout, page: usize, section: usize) -> HeaderVariant {
    let first = page == 0 || layout.body_area(page - 1).is_none_or(|(_, s)| s != section);
    if first && doc.sections.get(section).is_some_and(|s| s.page.first_page_differs) {
        HeaderVariant::First
    } else if doc.settings.even_odd_headers && page % 2 == 1 {
        HeaderVariant::Even
    } else {
        HeaderVariant::Default
    }
}

/// Creates the header or footer shown by a page if needed and puts the caret in it.
pub fn edit_margin(session: &mut Session, layout: &Layout, page: usize, footer: bool) -> bool {
    let Some((_, section)) = layout.body_area(page) else { return false };
    let variant = variant(session.doc(), layout, page, section);
    session.run(Command::EditHeader { section, footer, variant })
}

/// Outlines the margin being written in and names it.
pub(super) fn paint(ui: &Ui, session: &Session, layout: &Layout, sheet: &Sheet, lang: Lang) {
    let footer = match session.range().head.story {
        Story::Header { .. } => false,
        Story::Footer { .. } => true,
        _ => return,
    };
    let p = palette(ui.ctx());
    for page in sheet.shown() {
        let Some((body, _)) = layout.body_area(page) else { continue };
        let Some(rect) = sheet.place(page, body) else { continue };
        let Some(paper) = sheet.pages.get(page) else { continue };
        let y = if footer { rect.bottom() } else { rect.top() };
        let line = [egui::pos2(paper.left(), y), egui::pos2(paper.right(), y)];
        ui.painter().extend(egui::Shape::dashed_line(&line, Stroke::new(1.0, p.accent), 6.0, 4.0));
        let name = if footer { lang.pick("Pied de page", "Footer") } else { lang.pick("En-tête", "Header") };
        let at = egui::pos2(paper.left() + 8.0, y + if footer { 3.0 } else { -3.0 });
        let anchor = if footer { Align2::LEFT_TOP } else { Align2::LEFT_BOTTOM };
        ui.painter().text(at, anchor, name, FontId::proportional(12.0), p.accent);
    }
}
